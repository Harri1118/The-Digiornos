import { Database } from "bun:sqlite";
import { mkdir, rm } from "node:fs/promises";
import { dirname } from "node:path";
import { existsSync } from "node:fs";

// One row per NYC parcel: the "property_shape" primitive (see property_shape.md).
// Column names match the primitive's field names. Every column comes from MapPLUTO (locations.zip)
// except curmkttot and curtaxclass, which the CSV step fills from the financial roll CSV (NULL until then).
// AssessTot / AssessLand also exist in the CSV (curacttot / curactland).
const PROPERTIES_DDL = `
CREATE TABLE properties (
  -- Parcel ID + address (ZIP)
  BBL         INTEGER PRIMARY KEY,  -- borough(1) + block(5) + lot(4); = CSV parid
  BoroCode    INTEGER,              -- 1 Manhattan, 2 Bronx, 3 Brooklyn, 4 Queens, 5 Staten Island
  Borough     TEXT,                 -- MN, BX, BK, QN, SI
  Address     TEXT,                 -- house number + street name, e.g. '41-29 38 STREET'
  ZipCode     INTEGER,              -- from the ZIP file; if missing, the most common ZIP within 1 mile (same borough)

  -- Values
  AssessTot   INTEGER,              -- ZIP AssessTot = CSV curacttot
  AssessLand  INTEGER,              -- ZIP AssessLand = CSV curactland
  ExemptTot   INTEGER,              -- ZIP only
  curmkttot   INTEGER,              -- CSV market value, total (the price); AssessTot / r when the CSV gives none;
                                    -- else estimated from nearby parcels +/- 5% (parse/fillMissing.ts)
  curtaxclass TEXT,                 -- CSV tax class (1, 1A-1D, 2, 2A-2C, 3, 4), or the most common nearby if the CSV has none.
                                    -- r = 0.06 for class 1*, else 0.45

  -- Coordinates + parcel size (ZIP)
  Latitude    REAL,                 -- point inside the parcel, WGS84 degrees
  Longitude   REAL,
  XCoord      INTEGER,              -- same point, NY State Plane (EPSG:2263), US feet
  YCoord      INTEGER,
  Shape_Area  REAL,                 -- square feet

  -- Property type (ZIP), see parse/propertyType.ts
  LandUse     TEXT,                 -- PLUTO land-use category, '01'-'11'
  BldgClass   TEXT,                 -- PLUTO building class, e.g. 'A1', 'D4', 'V0'
  NumFloors   REAL,                 -- floors of the tallest building (0 = no building)
  UnitsRes    INTEGER,              -- residential units
  YearBuilt   INTEGER,              -- NULL when unknown (PLUTO's 0)
  PropertyType       TEXT NOT NULL, -- one of the 11 labels in PROPERTY_TYPES, e.g. 'One & two family homes'
  PropertyTypeSource TEXT NOT NULL, -- 'landuse' | 'bldgclass' | 'taxclass' | 'inferred'

  -- Parcel shape, from the .shp record (ZIP). Coordinates are NY State Plane, US feet.
  shape_type  INTEGER,              -- 5 = Polygon, 0 = no shape
  bbox_xmin   REAL,
  bbox_ymin   REAL,
  bbox_xmax   REAL,
  bbox_ymax   REAL,
  num_parts   INTEGER,              -- number of rings
  num_points  INTEGER,
  parts       BLOB,                 -- num_parts x int32 little-endian: index where each ring starts
  points      BLOB                  -- num_points x (float64 x, float64 y) little-endian; ring closes on its first point
);
`;

// Bumped whenever the table or the rows it keeps change; stamped as PRAGMA user_version. index.ts rebuilds a
// database whose stamp is older or that lacks a REQUIRED_COLUMNS column (e.g. one built by an older deploy on
// the volume), logging what changed since its version. Version 0 is the first schema (no stamp).
const SCHEMA_CHANGES: Record<number, string> = {
    1: "property type columns added, invalid parcels dropped",
    2: "validity rule changed: a parcel needs an address with a letter and coordinates, so streets without a house number are kept",
    3: "the prices CSV must have every column the build reads (curtaxclass was missing from the deployed file)",
};
export const SCHEMA_VERSION = 3;
export const REQUIRED_COLUMNS = ["LandUse", "BldgClass", "NumFloors", "UnitsRes", "YearBuilt", "PropertyType", "PropertyTypeSource"];

// Why the database at `path` must be rebuilt, or null when it can be used as it is.
export function rebuildReason(path: string): string | null {
    if (!existsSync(path)) return "no database yet";
    let db: Database | null = null;
    try {
        db = new Database(path, { readonly: true });
        const version = (db.query("PRAGMA user_version").get() as { user_version: number }).user_version;
        const columns = new Set(db.query<{ name: string }, []>("PRAGMA table_info(properties)").all().map((c) => c.name));
        if (columns.size === 0) return "the database has no properties table";
        const missing = REQUIRED_COLUMNS.filter((c) => !columns.has(c));
        if (version < SCHEMA_VERSION || missing.length) {
            const changes = Object.entries(SCHEMA_CHANGES).filter(([v]) => Number(v) > version).map(([v, change]) => `v${v}: ${change}`);
            return `the database is schema version ${version}, this build needs ${SCHEMA_VERSION}` +
                (changes.length ? ` (${changes.join("; ")})` : "") +
                (missing.length ? ` (missing columns: ${missing.join(", ")})` : "");
        }
        return null;
    } catch (error) {
        return `the database can't be read: ${error instanceof Error ? error.message : String(error)}`;
    } finally {
        db?.close();
    }
}

// Step 3: clear any previous (temporary) database at `path` and create a new one with the schema.
export async function prepareDb(path: string): Promise<void>{
    await mkdir(dirname(path), { recursive: true });
    for (const suffix of ["", "-journal", "-wal", "-shm"]) await rm(path + suffix, { force: true });
    const db = new Database(path, { create: true });
    try {
        runMigrations(db);
    } finally {
        db.close();
    }
}

function runMigrations(db: Database): void{
    db.run(PROPERTIES_DDL);
    db.run(`PRAGMA user_version = ${SCHEMA_VERSION}`);
}

