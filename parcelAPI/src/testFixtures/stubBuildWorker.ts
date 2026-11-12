// A stand-in for buildWorker.ts in app.test.ts. It posts a phase, then blocks its thread (as bun:sqlite does
// for minutes during a real build) until the test opens `gate`. Then it fails, or installs a one-parcel
// database at dbPath the way setupDb does (built elsewhere, then installDb).
import { parentPort, workerData } from "node:worker_threads";
import { Database } from "bun:sqlite";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { prepareDb } from "../prepareDB/preparedb";
import { installDb } from "../setupDb";
import type { BuildMessage } from "../app";

const { dbPath, gate, mode } = workerData as { dbPath: string; gate: SharedArrayBuffer; mode: "ok" | "fail" };
const post = (message: BuildMessage) => parentPort!.postMessage(message);

post({ phase: "stub: blocked" });
Atomics.wait(new Int32Array(gate), 0, 0);
if (mode === "fail") {
  post({ error: "stub build failed" });
} else {
  const dir = await mkdtemp(join(tmpdir(), "stub-build-"));
  const built = join(dir, "built.sqlite");
  await prepareDb(built);
  const db = new Database(built);
  db.run(`INSERT INTO properties (BBL, Address, Latitude, Longitude, curmkttot, PropertyType, PropertyTypeSource)
          VALUES (1000010001, '1 TEST STREET', 40.7, -74.0, 100000, 'Vacant land', 'landuse')`);
  db.close();
  await installDb(built, dbPath);
  await rm(dir, { recursive: true, force: true });
  post({ done: true });
}
