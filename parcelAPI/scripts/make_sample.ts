// Makes the small sample dataset in parcelAPI/sample/ (used by docker-compose and handy for local runs)
// from the full source files, so nobody has to download MapPLUTO (~150 MB) and the prices roll (~115 MB).
//
//   bun scripts/make_sample.ts <MapPLUTO shapefile zip> <prices CSV> [every=280]
//
// Keeps every Nth parcel the build would accept (an address with a letter + coordinates, parse/address.ts),
// in file order, so the sample covers all five boroughs in proportion to their parcels. Writes:
//   sample/locations.zip  MapPLUTO.{shp,shx,dbf,prj,cpg} with only those records (all fields kept)
//   sample/prices.csv     the header + the roll's rows for those parcels
// Needs the `zip` command. Sources: NYC DCP MapPLUTO and NYC DOF Property Valuation and Assessment Data
// (NYC Open Data, dataset 8y4t-faws); see sample/README.md.
import { createReadStream } from "node:fs";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { ByteReader, findEntry, openZip } from "../src/parse/zipEntries";
import { parcelProblem } from "../src/parse/address";

const [zipPath, csvPath, everyArg] = process.argv.slice(2);
if (!zipPath || !csvPath) {
  console.error("usage: bun scripts/make_sample.ts <MapPLUTO zip> <prices CSV> [every=280]");
  process.exit(1);
}
const every = Number(everyArg ?? 280);
const outDir = resolve(import.meta.dir, "../sample");

const zip = await openZip(zipPath);
const base = findEntry(zip.names, ".dbf")!.slice(0, -4);
const member = async (ext: string) => Buffer.from(await new Response(await zip.stream(`${base}${ext}`) as any).arrayBuffer());

// .dbf: 32-byte header, field descriptors, fixed-length records.
const dbf = new ByteReader(await zip.stream(`${base}.dbf`));
const dbfHeader = Buffer.from((await dbf.read(32))!);
const count = dbfHeader.readUInt32LE(4);
const headerLength = dbfHeader.readUInt16LE(8);
const recordLength = dbfHeader.readUInt16LE(10);
const descriptors = Buffer.from((await dbf.read(headerLength - 32))!);
const fields = new Map<string, { offset: number; length: number }>();
for (let i = 0, offset = 1; descriptors[i] !== 0x0d; i += 32) {
  fields.set(descriptors.toString("ascii", i, i + 11).replace(/\0.*$/, ""), { offset, length: descriptors[i + 16]! });
  offset += descriptors[i + 16]!;
}
const text = (record: Buffer, name: string) => {
  const f = fields.get(name)!;
  const value = record.toString("latin1", f.offset, f.offset + f.length).trim();
  return value === "" ? null : value;
};
const num = (record: Buffer, name: string) => {
  const value = Number(text(record, name) ?? NaN);
  return Number.isFinite(value) ? value : null;
};

// .shp: 100-byte header, then records of an 8-byte big-endian header + content.
const shp = new ByteReader(await zip.stream(`${base}.shp`));
const shpHeader = Buffer.from((await shp.read(100))!);

const dbfRecords: Buffer[] = [];
const shpContents: Buffer[] = [];
const bbls = new Set<string>();
let valid = 0;
for (let i = 0; i < count; i++) {
  const record = Buffer.from((await dbf.read(recordLength))!);
  const shpRecordHeader = (await shp.read(8))!;
  const content = Buffer.from((await shp.read(shpRecordHeader.readInt32BE(4) * 2))!);
  if (record[0] === 0x2a) continue; // deleted
  if (parcelProblem({ Address: text(record, "Address"), Latitude: num(record, "Latitude"), Longitude: num(record, "Longitude") })) continue;
  if (valid++ % every !== 0) continue;
  dbfRecords.push(record);
  shpContents.push(content);
  bbls.add(String(Math.round(num(record, "BBL")!)));
}
console.log(`kept ${dbfRecords.length} of ${valid} valid parcels (${count} records)`);

const work = await mkdtemp(join(tmpdir(), "parcel-sample-"));
try {
  const outDbfHeader = Buffer.from(dbfHeader);
  outDbfHeader.writeUInt32LE(dbfRecords.length, 4);
  await writeFile(join(work, "MapPLUTO.dbf"), Buffer.concat([outDbfHeader, descriptors, ...dbfRecords, Buffer.from([0x1a])]));

  // .shp records renumbered from 1; .shx holds each record's offset and content length (16-bit words).
  const shpParts: Buffer[] = [];
  const shxParts: Buffer[] = [];
  let offsetWords = 50;
  shpContents.forEach((content, i) => {
    const header = Buffer.alloc(8);
    header.writeInt32BE(i + 1, 0);
    header.writeInt32BE(content.length / 2, 4);
    shpParts.push(header, content);
    const index = Buffer.alloc(8);
    index.writeInt32BE(offsetWords, 0);
    index.writeInt32BE(content.length / 2, 4);
    shxParts.push(index);
    offsetWords += 4 + content.length / 2;
  });
  const outShpHeader = Buffer.from(shpHeader);
  outShpHeader.writeInt32BE(offsetWords, 24); // file length in 16-bit words
  const outShxHeader = Buffer.from(shpHeader);
  outShxHeader.writeInt32BE(50 + 4 * shpContents.length, 24);
  await writeFile(join(work, "MapPLUTO.shp"), Buffer.concat([outShpHeader, ...shpParts]));
  await writeFile(join(work, "MapPLUTO.shx"), Buffer.concat([outShxHeader, ...shxParts]));
  await writeFile(join(work, "MapPLUTO.prj"), await member(".prj"));
  await writeFile(join(work, "MapPLUTO.cpg"), await member(".cpg"));

  await mkdir(outDir, { recursive: true });
  await rm(join(outDir, "locations.zip"), { force: true });
  // -X: no extra file attributes; -D: no directory entries; -j: flat paths.
  const zipped = Bun.spawnSync(["zip", "-X", "-D", "-j", "-9", join(outDir, "locations.zip"),
    ...["shp", "shx", "dbf", "prj", "cpg"].map((ext) => join(work, `MapPLUTO.${ext}`))]);
  if (zipped.exitCode !== 0) throw new Error(`zip failed: ${zipped.stderr.toString()}`);
} finally {
  await rm(work, { recursive: true, force: true });
}

// The roll: header + rows whose parid (first column) is a kept BBL.
const lines: string[] = [];
let rows = 0;
for await (const line of createInterface({ input: createReadStream(csvPath), crlfDelay: Infinity })) {
  if (lines.length === 0) { lines.push(line); continue; }
  const parid = line.slice(0, line.indexOf(",")).replaceAll('"', "");
  if (bbls.has(parid)) { lines.push(line); rows++; }
}
await writeFile(join(outDir, "prices.csv"), lines.join("\n") + "\n");
console.log(`wrote ${outDir}/locations.zip and prices.csv (${rows} roll rows)`);
