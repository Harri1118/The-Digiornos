import { Database } from "bun:sqlite";
import { mkdir, rm } from "node:fs/promises";
import { dirname } from "node:path";
import { existsSync, readdirSync, readFileSync } from "node:fs";

// The schema lives in parcelAPI/migrations/*.sql (applied in name order to every fresh build);
// build-time scaffolding (temporary index / table for the fill step) in migrations/build/.
const MIGRATIONS_DIR = new URL("../../migrations/", import.meta.url);

/** The SQL of one file under parcelAPI/migrations/ (e.g. "build/fill_missing_setup.sql"). */
export function migrationSql(name: string): string {
    return readFileSync(new URL(name, MIGRATIONS_DIR), "utf8");
}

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
    const files = readdirSync(MIGRATIONS_DIR).filter((f) => f.endsWith(".sql")).sort();
    for (const file of files) db.run(migrationSql(file));
    db.run(`PRAGMA user_version = ${SCHEMA_VERSION}`);
}

