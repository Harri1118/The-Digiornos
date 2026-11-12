-- One row per NYC parcel: the "property_shape" primitive (see property_shape.md).
-- Column names match the primitive's field names. Every column comes from MapPLUTO (locations.zip)
-- except curmkttot and curtaxclass, which the CSV step fills from the financial roll CSV (NULL until then).
-- AssessTot / AssessLand also exist in the CSV (curacttot / curactland).
-- Applied by prepareDB/preparedb.ts (runMigrations) to every fresh build, files in name order.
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
