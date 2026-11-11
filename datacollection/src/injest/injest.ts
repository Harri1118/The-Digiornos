import { Readable } from "node:stream";
import type { ReadableStream as WebReadableStream } from "node:stream/web";
import { createWriteStream, existsSync } from "node:fs";
import { pipeline } from "node:stream/promises";
import { mkdir, rename, rm, stat } from "node:fs/promises";
import { basename, dirname } from "node:path";
import { Worker } from "node:worker_threads";

export type PrepareState = "pending" | "downloading" | "loading" | "indexing" | "ready" | "error";

export interface PrepareProgress {
  state: PrepareState;
  done: number;
  total: number;
  message: string;
}

export interface PrepareOptions {
  dbFile: string;
  sourceUrl: string;
  // Use an already-downloaded zip instead of fetching sourceUrl (local development).
  sourceZip?: string;
  onProgress: (progress: PrepareProgress) => void;
}

// Download `url` to `target`, reporting progress as it goes:
//   pending (request sent) -> downloading (every 5%, or every 10 MB when the size is unknown) -> ready.
export async function downloadLink(url: string, target: string, label: string, onProgress: PrepareOptions["onProgress"]): Promise<void>{
  onProgress({ state: "pending", done: 0, total: 0, message: `Requesting ${label}` });
  await mkdir(dirname(target), { recursive: true });
  const response = await fetch(url);
  if (!response.ok || !response.body) throw new Error(`Download failed: HTTP ${response.status} ${response.statusText}`);
  // Size is unknown when the server streams the body (e.g. the Open Data CSV) or compresses it in
  // transit (fetch decompresses, so Content-Length would not match the bytes we count).
  const total = response.headers.get("content-encoding") ? 0 : Number(response.headers.get("content-length")) || 0;
  const step = total ? total / 20 : 10_000_000;
  let done = 0;
  let reported = 0;
  const body = Readable.fromWeb(response.body as WebReadableStream);
  body.on("data", (chunk: Buffer) => {
    done += chunk.length;
    if (done - reported >= step) {
      reported = done;
      onProgress({ state: "downloading", done, total, message: `Downloading ${label}` });
    }
  });
  const partial = `${target}.part`;
  await pipeline(body, createWriteStream(partial));
  await rename(partial, target);
  onProgress({ state: "ready", done, total: total || done, message: `Downloaded ${label}` });
}

const mb = (bytes: number) => (bytes / 1e6).toFixed(1);

// Download one file in the prepare worker, printing its progress to the console.
// Resolves when the worker reports "ready"; rejects on an error or a crashed worker.
export function prepare(url: string, target: string): Promise<void> {
  const label = basename(target);
  return new Promise((done, fail) => {
    const worker = new Worker(new URL("./worker.ts", import.meta.url), {
      workerData: { url, target, label },
    });
    worker.on("message", (progress: PrepareProgress) => {
      if (progress.state === "error") {
        console.error(`[${label}] failed: ${progress.message}`);
        fail(new Error(`${label}: ${progress.message}`));
        return;
      }
      const amount = progress.total
        ? `${mb(progress.done)} / ${mb(progress.total)} MB (${((progress.done / progress.total) * 100).toFixed(0)}%)`
        : `${mb(progress.done)} MB`;
      console.log(`[${label}] ${progress.message}${progress.state === "pending" ? "..." : `: ${amount}`}`);
      if (progress.state === "ready") done();
    });
    worker.on("error", (error: Error) => {
      console.error(`[${label}] worker error:`, error);
      fail(error);
    });
    worker.on("exit", (code) => {
      if (code !== 0) fail(new Error(`${label}: worker exited with code ${code}`));
    });
  });
}
