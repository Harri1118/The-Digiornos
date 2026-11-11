// Minimal ZIP reader: opens a member of a .zip as a stream, decompressing on the fly, without
// extracting anything to disk. Several members can be streamed at the same time.
// Supports "stored" (0) and "deflate" (8) members; not ZIP64 (files and archive must be < 4 GB).
import { createReadStream } from "node:fs";
import { open } from "node:fs/promises";
import { createInflateRaw } from "node:zlib";
import type { Readable } from "node:stream";

interface ZipEntry {
  name: string;
  method: number;
  compressedSize: number;
  size: number;
  localHeaderOffset: number;
}

export interface ZipArchive {
  names: string[];
  size(name: string): number;
  stream(name: string): Promise<Readable>;
}

const EOCD_SIGNATURE = 0x06054b50;
const CENTRAL_SIGNATURE = 0x02014b50;
const LOCAL_SIGNATURE = 0x04034b50;
const ZIP64_MARKER = 0xffffffff;

export async function openZip(path: string): Promise<ZipArchive> {
  const file = await open(path, "r");
  try {
    const { size: fileSize } = await file.stat();
    // The end-of-central-directory record sits in the last 22 bytes + an optional comment (<= 64 KB).
    const tailSize = Math.min(fileSize, 22 + 0xffff);
    const tail = Buffer.alloc(tailSize);
    await file.read(tail, 0, tailSize, fileSize - tailSize);
    let eocd = -1;
    for (let i = tailSize - 22; i >= 0; i--) {
      if (tail.readUInt32LE(i) === EOCD_SIGNATURE) { eocd = i; break; }
    }
    if (eocd < 0) throw new Error(`${path}: not a zip file (no end-of-central-directory record)`);
    const count = tail.readUInt16LE(eocd + 10);
    const cdSize = tail.readUInt32LE(eocd + 12);
    const cdOffset = tail.readUInt32LE(eocd + 16);
    if (cdOffset === ZIP64_MARKER || cdSize === ZIP64_MARKER) throw new Error(`${path}: ZIP64 archives are not supported`);

    const cd = Buffer.alloc(cdSize);
    await file.read(cd, 0, cdSize, cdOffset);
    const entries = new Map<string, ZipEntry>();
    for (let pos = 0, i = 0; i < count; i++) {
      if (cd.readUInt32LE(pos) !== CENTRAL_SIGNATURE) throw new Error(`${path}: corrupt central directory`);
      const nameLength = cd.readUInt16LE(pos + 28);
      const extraLength = cd.readUInt16LE(pos + 30);
      const commentLength = cd.readUInt16LE(pos + 32);
      const entry: ZipEntry = {
        name: cd.toString("utf8", pos + 46, pos + 46 + nameLength),
        method: cd.readUInt16LE(pos + 10),
        compressedSize: cd.readUInt32LE(pos + 20),
        size: cd.readUInt32LE(pos + 24),
        localHeaderOffset: cd.readUInt32LE(pos + 42),
      };
      if ([entry.compressedSize, entry.size, entry.localHeaderOffset].includes(ZIP64_MARKER)) {
        throw new Error(`${path}: ${entry.name} needs ZIP64, which is not supported`);
      }
      entries.set(entry.name, entry);
      pos += 46 + nameLength + extraLength + commentLength;
    }

    const get = (name: string): ZipEntry => {
      const entry = entries.get(name);
      if (!entry) throw new Error(`${path}: no member named ${name}`);
      return entry;
    };

    return {
      names: [...entries.keys()],
      size: (name) => get(name).size,
      async stream(name) {
        const entry = get(name);
        // The data starts after the local header, whose name/extra lengths can differ from the central directory's.
        const header = Buffer.alloc(30);
        const local = await open(path, "r");
        try {
          await local.read(header, 0, 30, entry.localHeaderOffset);
        } finally {
          await local.close();
        }
        if (header.readUInt32LE(0) !== LOCAL_SIGNATURE) throw new Error(`${path}: corrupt local header for ${name}`);
        const start = entry.localHeaderOffset + 30 + header.readUInt16LE(26) + header.readUInt16LE(28);
        const raw = createReadStream(path, { start, end: start + entry.compressedSize - 1, highWaterMark: 1 << 20 });
        if (entry.method === 0) return raw;
        if (entry.method === 8) return raw.pipe(createInflateRaw({ chunkSize: 1 << 20 }));
        throw new Error(`${path}: ${name} uses unsupported compression method ${entry.method}`);
      },
    };
  } finally {
    await file.close();
  }
}

// Reads exact byte counts from a stream (records are fixed or length-prefixed, chunks are not).
export class ByteReader {
  private buffer = Buffer.alloc(0);
  private offset = 0;
  private iterator: AsyncIterator<Buffer>;
  private ended = false;

  constructor(stream: Readable) {
    this.iterator = stream[Symbol.asyncIterator]();
  }

  // Exactly `n` bytes, or null if the stream ends first.
  async read(n: number): Promise<Buffer | null> {
    while (this.buffer.length - this.offset < n) {
      if (this.ended) return null;
      const { value, done } = await this.iterator.next();
      if (done) { this.ended = true; continue; }
      this.buffer = Buffer.concat([this.buffer.subarray(this.offset), value]);
      this.offset = 0;
    }
    const out = this.buffer.subarray(this.offset, this.offset + n);
    this.offset += n;
    return out;
  }
}

// The first entry with this extension, skipping the hidden files macOS Finder adds when it zips something
// (`__MACOSX/…` and `._name` resource-fork copies, which have the same extension but aren't the file).
export function findEntry(names: string[], extension: string): string | undefined {
  const ext = extension.toLowerCase();
  return names.find((name) => {
    const base = name.split("/").pop() ?? "";
    return name.toLowerCase().endsWith(ext) && !name.startsWith("__MACOSX/") && !base.startsWith("._");
  });
}
