// Record-by-record readers for the two MapPLUTO files we need: the .dbf (attributes) and the
// .shp (parcel shapes). Record n of one belongs to record n of the other.
import type { Readable } from "node:stream";
import { ByteReader } from "./zipEntries";

export interface DbfField {
  type: string;   // C text, N whole number, F decimal (scientific notation), D date, L logical
  offset: number; // byte offset inside the record (byte 0 is the deleted flag)
  length: number;
}

export interface DbfRecord {
  deleted: boolean;
  bytes: Buffer;
}

export interface DbfFile {
  count: number;
  fields: Map<string, DbfField>;
  records: AsyncGenerator<DbfRecord>;
}

// dBase III: 32-byte header, 32-byte field descriptors ending in 0x0D, then fixed-width records.
export async function readDbf(stream: Readable): Promise<DbfFile> {
  const reader = new ByteReader(stream);
  const header = await reader.read(32);
  if (!header) throw new Error(".dbf is empty");
  const count = header.readUInt32LE(4);
  const headerLength = header.readUInt16LE(8);
  const recordLength = header.readUInt16LE(10);
  const descriptors = await reader.read(headerLength - 32);
  if (!descriptors) throw new Error(".dbf header is truncated");
  const fields = new Map<string, DbfField>();
  for (let i = 0, offset = 1; i + 32 <= descriptors.length && descriptors[i] !== 0x0d; i += 32) {
    const name = descriptors.toString("ascii", i, i + 11).replace(/\0.*$/, "");
    const length = descriptors[i + 16]!;
    fields.set(name, { type: String.fromCharCode(descriptors[i + 11]!), offset, length });
    offset += length;
  }
  async function* records(): AsyncGenerator<DbfRecord> {
    for (let i = 0; i < count; i++) {
      const bytes = await reader.read(recordLength);
      if (!bytes) throw new Error(`.dbf ended after ${i} of ${count} records`);
      yield { deleted: bytes[0] === 0x2a /* '*' */, bytes };
    }
  }
  return { count, fields, records: records() };
}

export interface ShpRecord {
  shapeType: number;  // 0 = null shape, 5 = Polygon (15 PolygonZ, 25 PolygonM)
  bbox: [number, number, number, number] | null;
  numParts: number;
  numPoints: number;
  parts: Buffer | null;   // numParts x int32 LE
  points: Buffer | null;  // numPoints x (float64 x, float64 y) LE
}

const POLYGON_TYPES = new Set([5, 15, 25]);

// 100-byte file header, then per record an 8-byte big-endian header (number, content length in
// 16-bit words) followed by little-endian content.
export async function* readShp(stream: Readable): AsyncGenerator<ShpRecord> {
  const reader = new ByteReader(stream);
  if (!(await reader.read(100))) throw new Error(".shp is empty");
  for (;;) {
    const recordHeader = await reader.read(8);
    if (!recordHeader) return;
    const content = await reader.read(recordHeader.readInt32BE(4) * 2);
    if (!content) throw new Error(".shp record is truncated");
    const shapeType = content.readInt32LE(0);
    if (!POLYGON_TYPES.has(shapeType)) {
      yield { shapeType, bbox: null, numParts: 0, numPoints: 0, parts: null, points: null };
      continue;
    }
    const numParts = content.readInt32LE(36);
    const numPoints = content.readInt32LE(40);
    const pointsStart = 44 + 4 * numParts;
    yield {
      shapeType,
      bbox: [content.readDoubleLE(4), content.readDoubleLE(12), content.readDoubleLE(20), content.readDoubleLE(28)],
      numParts,
      numPoints,
      parts: content.subarray(44, pointsStart),
      points: content.subarray(pointsStart, pointsStart + 16 * numPoints),
    };
  }
}

// Field value helpers: trimmed text (null when empty) and numbers (null when empty / unparseable).
export function dbfText(record: DbfRecord, field: DbfField | undefined, encoding: BufferEncoding): string | null {
  if (!field) return null;
  const value = record.bytes.toString(encoding, field.offset, field.offset + field.length).trim();
  return value === "" ? null : value;
}

export function dbfNumber(record: DbfRecord, field: DbfField | undefined): number | null {
  const raw = dbfText(record, field, "latin1");
  if (raw === null) return null;
  const value = Number(raw); // handles plain and scientific notation, e.g. BBL "4.00215001500e+09"
  return Number.isFinite(value) ? value : null;
}
