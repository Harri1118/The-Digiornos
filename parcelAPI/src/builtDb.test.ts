import { beforeAll, describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { parcelProblem } from "./parse/address";
import { PROPERTY_TYPES } from "./parse/propertyType";
import { rebuildReason, SCHEMA_VERSION } from "./prepareDB/preparedb";

// Checks a database built by the importer: DB_PATH, or parcelAPI/db/locations.sqlite (as index.ts).
// Skipped when there is none (e.g. a fresh checkout); build one with `bun run start`.
const dbPath = process.env.DB_PATH ?? resolve(import.meta.dir, "../db/locations.sqlite");

describe.skipIf(!existsSync(dbPath))(`built database (${dbPath})`, () => {
  // Opened in beforeAll: Bun runs a skipped describe's body too, and there may be no file to open.
  let db: Database;
  beforeAll(() => { db = new Database(dbPath, { readonly: true }); });

  test("is the current schema", () => {
    expect(rebuildReason(dbPath)).toBeNull();
    expect((db.query("PRAGMA user_version").get() as { user_version: number }).user_version).toBe(SCHEMA_VERSION);
  });

  test("has 0 invalid entries: every parcel has an address with a letter in it and coordinates", () => {
    const rows = db.query<{ BBL: number; Address: string | null; Latitude: number | null; Longitude: number | null }, []>(
      "SELECT BBL, Address, Latitude, Longitude FROM properties",
    ).all();
    expect(rows.length).toBeGreaterThan(0);
    const invalid = rows.filter((r) => parcelProblem(r)).map((r) => `${r.BBL} "${r.Address}": ${parcelProblem(r)}`);
    expect(invalid).toEqual([]);
  });

  test("every parcel has one of the 11 property types and a source", () => {
    const labels = Object.values(PROPERTY_TYPES) as string[];
    const types = db.query<{ PropertyType: string | null }, []>("SELECT DISTINCT PropertyType FROM properties").all();
    expect(types.every((t) => t.PropertyType !== null && labels.includes(t.PropertyType))).toBe(true);
    const sources = db.query<{ s: string | null }, []>("SELECT DISTINCT PropertyTypeSource AS s FROM properties").all().map((r) => r.s);
    expect(sources.every((s) => ["landuse", "bldgclass", "taxclass", "inferred"].includes(s!))).toBe(true);
  });
});
