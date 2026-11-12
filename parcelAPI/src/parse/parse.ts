import { Database } from "bun:sqlite";
import { basename } from "node:path";
import { createReadStream } from "node:fs";
import type { Readable } from "node:stream";
import { findEntry, openZip } from "./zipEntries";
import { readCsvRows } from "./csv";
import { fillMissingValues } from "./fillMissing";
import { dbfNumber, dbfText, readDbf, readShp } from "./mappluto";
import { PARCEL_PROBLEMS, parcelProblem, type ParcelProblem } from "./address";
import { derivePropertyType, type PropertyTypeInput } from "./propertyType";

// The prices CSV columns the build reads. A file without one is refused (the build fails and the old
// database stays) rather than producing parcels with no tax class or price.
export const PRICE_CSV_COLUMNS = ["parid", "easement", "housenum_lo", "street_name", "zip_code", "curmkttot", "curtaxclass"];

const PROGRESS_EVERY = 100_000;

const EXAMPLES_PER_REASON = 5;

// Step 4a: read MapPLUTO (.shp + .dbf) straight out of the ZIP, record by record, and insert one
// `properties` row per parcel that can be in the game: an address with a letter in it and coordinates
// (parse/address.ts). The rest are dropped and reported by reason. One transaction for the whole ZIP.
export async function insertParcelsFromZip(dbPath: string, zipFile: string): Promise<void>{
  const label = basename(zipFile);
  const zip = await openZip(zipFile);
  const base = findEntry(zip.names, ".dbf")?.slice(0, -4);
  if (!base || !zip.names.includes(`${base}.shp`)) throw new Error(`${label}: no .dbf + .shp shapefile found`);
  const encoding: BufferEncoding = zip.names.includes(`${base}.cpg`) ? "utf8" : "latin1";

  const dbf = await readDbf(await zip.stream(`${base}.dbf`));
  const shapes = readShp(await zip.stream(`${base}.shp`));
  const f = (name: string) => {
    const field = dbf.fields.get(name);
    if (!field) throw new Error(`${label}: .dbf has no ${name} field`);
    return field;
  };
  const fields = {
    BBL: f("BBL"), BoroCode: f("BoroCode"), Borough: f("Borough"), Address: f("Address"), ZipCode: f("ZipCode"),
    AssessTot: f("AssessTot"), AssessLand: f("AssessLand"), ExemptTot: f("ExemptTot"),
    Latitude: f("Latitude"), Longitude: f("Longitude"), XCoord: f("XCoord"), YCoord: f("YCoord"),
    Shape_Area: f("Shape_Area"),
    LandUse: f("LandUse"), BldgClass: f("BldgClass"), NumFloors: f("NumFloors"), UnitsRes: f("UnitsRes"), YearBuilt: f("YearBuilt"),
  };

  const db = new Database(dbPath);
  db.run("PRAGMA synchronous = OFF"); // the database is rebuilt from scratch, so skip fsyncs while loading
  const insert = db.prepare(`
    INSERT INTO properties (
      BBL, BoroCode, Borough, Address, ZipCode, AssessTot, AssessLand, ExemptTot,
      Latitude, Longitude, XCoord, YCoord, Shape_Area,
      shape_type, bbox_xmin, bbox_ymin, bbox_xmax, bbox_ymax, num_parts, num_points, parts, points,
      LandUse, BldgClass, NumFloors, UnitsRes, YearBuilt, PropertyType, PropertyTypeSource
    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`);

  const counts = { inserted: 0, deleted: 0, noZip: 0, noShape: 0 };
  const dropped = new Map<ParcelProblem, { count: number; examples: string[] }>(PARCEL_PROBLEMS.map((p) => [p, { count: 0, examples: [] }]));
  console.log(`[${label}] Inserting ${dbf.count.toLocaleString()} parcel records into ${basename(dbPath)}...`);
  db.run("BEGIN");
  try {
    for await (const record of dbf.records) {
      const shape = (await shapes.next()).value;
      if (!shape) throw new Error(`${label}: .shp has fewer records than .dbf`);
      if (record.deleted) { counts.deleted++; continue; }

      const bbl = dbfNumber(record, fields.BBL);
      if (bbl === null) throw new Error(`${label}: record without a BBL`);
      const address = dbfText(record, fields.Address, encoding);
      const zipCode = dbfNumber(record, fields.ZipCode) || null; // MapPLUTO writes 0 for "no ZIP"
      const latitude = dbfNumber(record, fields.Latitude);
      const longitude = dbfNumber(record, fields.Longitude);

      // A parcel that isn't a real, mappable address is dropped. A missing ZIP code is not a problem: it's
      // filled in by transaction 3 (fillMissingValues) from the parcels around it.
      const problem = parcelProblem({ Address: address, Latitude: latitude, Longitude: longitude });
      if (problem) {
        const d = dropped.get(problem)!;
        d.count++;
        if (d.examples.length < EXAMPLES_PER_REASON) d.examples.push(`${Math.round(bbl)} "${address ?? ""}"`);
        continue;
      }
      if (!zipCode) counts.noZip++;
      if (!shape.points) counts.noShape++;
      const landUse = dbfText(record, fields.LandUse, encoding);
      const bldgClass = dbfText(record, fields.BldgClass, encoding);
      const numFloors = dbfNumber(record, fields.NumFloors);
      // Steps 1-2 of the type (LandUse, BldgClass); updatePropertyTypes finishes the rest once the tax class is in.
      const type = derivePropertyType({ LandUse: landUse, BldgClass: bldgClass, NumFloors: numFloors, curtaxclass: null, AssessLand: null, AssessTot: null });

      insert.run(
        Math.round(bbl),
        dbfNumber(record, fields.BoroCode),
        dbfText(record, fields.Borough, encoding),
        address,
        zipCode,
        dbfNumber(record, fields.AssessTot),
        dbfNumber(record, fields.AssessLand),
        dbfNumber(record, fields.ExemptTot),
        latitude,
        longitude,
        dbfNumber(record, fields.XCoord),
        dbfNumber(record, fields.YCoord),
        dbfNumber(record, fields.Shape_Area),
        shape.shapeType,
        shape.bbox?.[0] ?? null,
        shape.bbox?.[1] ?? null,
        shape.bbox?.[2] ?? null,
        shape.bbox?.[3] ?? null,
        shape.numParts,
        shape.numPoints,
        shape.parts,
        shape.points,
        landUse,
        bldgClass,
        numFloors,
        dbfNumber(record, fields.UnitsRes),
        dbfNumber(record, fields.YearBuilt) || null, // PLUTO writes 0 for "unknown"
        type.type,
        type.source,
      );
      counts.inserted++;
      if (counts.inserted % PROGRESS_EVERY === 0) {
        console.log(`[${label}] Inserted ${counts.inserted.toLocaleString()} / ${dbf.count.toLocaleString()} parcels`);
      }
    }
    if (!(await shapes.next()).done) throw new Error(`${label}: .shp has more records than .dbf`);
    db.run("COMMIT");
  } catch (error) {
    db.run("ROLLBACK");
    throw error;
  } finally {
    db.close();
  }
  const droppedTotal = [...dropped.values()].reduce((n, d) => n + d.count, 0);
  console.log(
    `[${label}] Done: ${counts.inserted.toLocaleString()} parcels inserted; ${counts.deleted} deleted records skipped.` +
    ` Of those inserted: ${counts.noZip.toLocaleString()} without a ZIP code (filled in later), ${counts.noShape.toLocaleString()} without a shape.` +
    ` Dropped ${droppedTotal.toLocaleString()} without an address (blank or no letters) or coordinates:`,
  );
  for (const [reason, d] of dropped) {
    if (d.count) console.log(`[${label}]   ${reason}: ${d.count.toLocaleString()}, e.g. ${d.examples.join(", ")}`);
  }
}

// Step 4b: read the financial roll CSV row by row and fill in the fields the ZIP lacks (curmkttot,
// the market value, and curtaxclass) on the matching parcel (properties.BBL = CSV parid). Rows without
// an address (house number + street) are rejected; a missing or malformed CSV ZIP is only counted, since
// the parcel's ZIP comes from the ZIP file. Then parcels the CSV gives no price
// (e.g. condo buildings, valued per unit) get one from their assessed value: AssessTot / r.
// One transaction for the whole step.
export async function updatePricesFromCsv(dbPath: string, csv: Readable, label: string): Promise<void>{
  const db = new Database(dbPath);
  db.run("PRAGMA synchronous = OFF");
  const update = db.prepare("UPDATE properties SET curmkttot = ?, curtaxclass = ? WHERE BBL = ?");
  // Assessed value = market value x r, where r is fixed by tax class: 6% for class 1 (1A-1D too), 45% otherwise.
  const priceFromAssessed = db.prepare(`
    UPDATE properties
    SET curmkttot = CAST(ROUND(AssessTot / CASE WHEN curtaxclass LIKE '1%' THEN 0.06 ELSE 0.45 END) AS INTEGER)
    WHERE (curmkttot IS NULL OR curmkttot = 0) AND AssessTot > 0 AND curtaxclass IS NOT NULL`);
  const counts = { rows: 0, rejected: 0, badZip: 0, notParcel: 0, updated: 0, noMatch: 0, fromAssessed: 0 };
  console.log(`[${label}] Matching CSV rows to parcels in ${basename(dbPath)}...`);
  db.run("BEGIN");
  try {
    for await (const row of readCsvRows(csv, PRICE_CSV_COLUMNS)) {
      counts.rows++;
      if (counts.rows % PROGRESS_EVERY === 0) console.log(`[${label}] Read ${counts.rows.toLocaleString()} CSV rows`);

      const address = `${row.housenum_lo ?? ""} ${row.street_name ?? ""}`.trim();
      const zipCode = (row.zip_code ?? "").trim();
      if (!address) { counts.rejected++; continue; }
      if (!/^\d{5}$/.test(zipCode) || zipCode === "00000") counts.badZip++; // e.g. "0", the CSV's "no ZIP"

      // Only plain 10-digit parcel IDs can match a BBL; easement records ("1000010010E") never overwrite a parcel.
      const parid = (row.parid ?? "").trim();
      if (!/^\d{10}$/.test(parid)) { counts.notParcel++; continue; }

      const marketValue = row.curmkttot === "" || row.curmkttot === undefined ? null : Number(row.curmkttot);
      const taxClass = (row.curtaxclass ?? "").trim() || null;
      const result = update.run(Number.isFinite(marketValue) ? marketValue : null, taxClass, Number(parid));
      if (result.changes > 0) counts.updated++;
      else counts.noMatch++;
    }
    counts.fromAssessed = priceFromAssessed.run().changes;
    db.run("COMMIT");
  } catch (error) {
    db.run("ROLLBACK");
    throw error;
  } finally {
    db.close();
  }
  console.log(
    `[${label}] Done: ${counts.rows.toLocaleString()} CSV rows read; ${counts.updated.toLocaleString()} parcels updated.` +
    ` Rejected ${counts.rejected.toLocaleString()} without an address` +
    ` (accepted ${counts.badZip.toLocaleString()} with a missing or malformed ZIP),` +
    ` skipped ${counts.notParcel.toLocaleString()} easement records;` +
    ` ${counts.noMatch.toLocaleString()} had no matching parcel (mostly condo units).` +
    ` Priced ${counts.fromAssessed.toLocaleString()} more parcels from AssessTot / r.`,
  );
}

// Step 4c: finish the property type of the parcels LandUse and BldgClass couldn't decide, now that the
// roll's tax class is in (before fillMissingValues, which gives unclassed parcels their neighbours' class),
// then log the distribution by type and by source.
export function updatePropertyTypes(dbPath: string): void{
  const label = basename(dbPath);
  const db = new Database(dbPath);
  db.run("PRAGMA synchronous = OFF");
  const rows = db
    .query<PropertyTypeInput & { BBL: number }, []>(
      "SELECT BBL, LandUse, BldgClass, NumFloors, curtaxclass, AssessLand, AssessTot FROM properties WHERE PropertyTypeSource = 'inferred'",
    )
    .all();
  const update = db.prepare("UPDATE properties SET PropertyType = ?, PropertyTypeSource = ? WHERE BBL = ?");
  db.transaction(() => {
    for (const row of rows) {
      const { type, source } = derivePropertyType(row);
      update.run(type, source, row.BBL);
    }
  })();
  const tally = (column: string) =>
    db.query<{ k: string; n: number }, []>(`SELECT ${column} AS k, COUNT(*) AS n FROM properties GROUP BY k ORDER BY n DESC`).all()
      .map((r) => `${r.k} ${r.n.toLocaleString()}`).join(", ");
  console.log(`[${label}] Property types: ${rows.length.toLocaleString()} undecided by LandUse / BldgClass re-derived from the tax class and values.`);
  console.log(`[${label}]   by type: ${tally("PropertyType")}`);
  console.log(`[${label}]   by source: ${tally("PropertyTypeSource")}`);
  db.close();
}

// Step 4 with a raw CSV: transaction 1 inserts the parcels from the ZIP, transaction 2 fills in the CSV
// fields, then the property types are finished, and transaction 3 fills whatever is still missing.
// `onPhase` is told each step as it starts (/health shows it during a build).
export async function constructRowsRawCSV(dbPath: string, zipFile: string, csv: string, onPhase: (phase: string) => void = () => {}){
  onPhase("importing parcels");
  await insertParcelsFromZip(dbPath, zipFile);
  onPhase("matching prices");
  await updatePricesFromCsv(dbPath, createReadStream(csv), basename(csv));
  onPhase("property types");
  updatePropertyTypes(dbPath);
  fillMissingValues(dbPath, (step) => onPhase(`filling missing values: ${step}`));
}

// Step 4 with a zipped CSV: same, the CSV is streamed out of its ZIP.
export async function constructRows(dbPath: string, zipFile: string, csvZip: string, onPhase: (phase: string) => void = () => {}){
  onPhase("importing parcels");
  await insertParcelsFromZip(dbPath, zipFile);
  onPhase("matching prices");
  const zip = await openZip(csvZip);
  const member = findEntry(zip.names, ".csv");
  if (!member) throw new Error(`${basename(csvZip)}: no .csv file inside`);
  await updatePricesFromCsv(dbPath, await zip.stream(member), `${basename(csvZip)}:${member}`);
  onPhase("property types");
  updatePropertyTypes(dbPath);
  fillMissingValues(dbPath, (step) => onPhase(`filling missing values: ${step}`));
}

//export async function* yieldCSV(csvPath: string):
