// One row of the `properties` table (see prepareDB/preparedb.ts and property_shape.md), exactly as
// bun:sqlite returns it from `SELECT * FROM properties`: same field names, INTEGER/REAL -> number,
// TEXT -> string, BLOB -> Uint8Array.
// Non-null fields are guaranteed by the importer (parse.ts): BBL always exists, every parcel has an
// address with a letter in it (a street address, a street alone or a PO box) and coordinates
// (parse/address.ts; invalid parcels are never inserted), a
// ZipCode (filled in from neighbours when missing) and a PropertyType. Everything else is NULL when the
// source has no value.
import type { PropertyType, PropertyTypeSource } from "../parse/propertyType";

export interface PropertyDTO {
  // Parcel ID + address (ZIP)
  BBL: number;                // borough(1) + block(5) + lot(4), e.g. 4002150015; = CSV parid
  BoroCode: number | null;    // 1 Manhattan, 2 Bronx, 3 Brooklyn, 4 Queens, 5 Staten Island
  Borough: string | null;     // MN, BX, BK, QN, SI
  Address: string;            // house number + street name, e.g. "41-29 38 STREET", or a street alone ("CARDER ROAD")
  ZipCode: number;            // from the ZIP file, or the most common ZIP within 1 mile in the same borough

  // Values
  AssessTot: number | null;   // assessed value, total (a fraction of market value, not the price)
  AssessLand: number | null;  // assessed value, land only
  ExemptTot: number | null;   // exempt amount of the assessed value
  curmkttot: number | null;   // market value, total: the price (CSV; else AssessTot / r; else estimated from nearby parcels +/- 5%)
  curtaxclass: string | null; // tax class (CSV, or the most common nearby): "1", "1A"-"1D", "2", "2A"-"2C", "3", "4". r = 0.06 for class 1*, else 0.45

  // Coordinates + parcel size (ZIP)
  Latitude: number;           // point inside the parcel, WGS84 degrees
  Longitude: number;
  XCoord: number | null;      // same point, NY State Plane (EPSG:2263), US feet
  YCoord: number | null;
  Shape_Area: number | null;  // square feet

  // Property type (ZIP), see parse/propertyType.ts
  LandUse: string | null;     // PLUTO land-use category, "01"-"11"
  BldgClass: string | null;   // PLUTO building class, e.g. "A1", "D4", "V0"
  NumFloors: number | null;   // floors of the tallest building (0 = no building)
  UnitsRes: number | null;    // residential units
  YearBuilt: number | null;   // year built; null when unknown
  PropertyType: PropertyType; // one of 11 labels, e.g. "One & two family homes", "Parking", "Vacant land"
  PropertyTypeSource: PropertyTypeSource; // what decided it: "landuse" | "bldgclass" | "taxclass" | "inferred"

  // Parcel shape (ZIP .shp record). Coordinates are NY State Plane, US feet.
  shape_type: number;         // 5 = Polygon, 0 = no shape
  bbox_xmin: number | null;
  bbox_ymin: number | null;
  bbox_xmax: number | null;
  bbox_ymax: number | null;
  num_parts: number;          // number of rings
  num_points: number;
  parts: Uint8Array | null;   // num_parts x int32 little-endian: index where each ring starts
  points: Uint8Array | null;  // num_points x (float64 x, float64 y) little-endian; each ring closes on its first point
}
