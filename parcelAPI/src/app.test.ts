import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildInWorker, startApp } from "./app";
import { prepareDb } from "./prepareDB/preparedb";
import { installDb } from "./setupDb";

const STUB = new URL("./testFixtures/stubBuildWorker.ts", import.meta.url);
const SOURCE = new URL(import.meta.url).href; // a file:// link that exists, so the source check passes

let dir: string;
let dbPath: string;
beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "parcel-app-test-"));
  dbPath = join(dir, "locations.sqlite");
});
afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

// A database from an older deploy: schema version 1, so the app rebuilds it.
function oldDatabase(path: string) {
  const db = new Database(path, { create: true });
  db.run("CREATE TABLE properties (BBL INTEGER PRIMARY KEY, Address TEXT)");
  db.run("INSERT INTO properties VALUES (1, 'OLD')");
  db.run("PRAGMA user_version = 1");
  db.close();
}

// Starts the app with the stub build worker; the build blocks until open() is called.
function startWithStub(mode: "ok" | "fail") {
  const gate = new SharedArrayBuffer(4);
  const app = startApp({
    dbPath, port: 0, zipLink: SOURCE, csvLink: SOURCE, csvVariable: "CSV_RAW_LINK",
    build: (onPhase) => buildInWorker(STUB, { dbPath, gate, mode }, onPhase),
  });
  const open = () => { Atomics.store(new Int32Array(gate), 0, 1); Atomics.notify(new Int32Array(gate), 0); };
  const get = (path: string, init?: RequestInit) => fetch(new URL(path, app.server.url), init);
  return { ...app, open, get };
}

async function until(check: () => boolean | Promise<boolean>, ms = 5000) {
  const end = Date.now() + ms;
  while (!(await check())) {
    if (Date.now() > end) throw new Error("timed out");
    await Bun.sleep(10);
  }
}

describe("the build runs in a worker", () => {
  test("/health answers 503 'building' with the phase while the build blocks its thread, then 200", async () => {
    const app = startWithStub("ok");
    try {
      await until(() => app.health.phase === "stub: blocked");
      for (let i = 0; i < 3; i++) {
        const res = await app.get("/health");
        expect(res.status).toBe(503);
        const body = (await res.json()) as any;
        expect(body.status).toBe("building");
        expect(body.database.buildReason).toBe("no database yet");
        expect(body.database.phase).toBe("stub: blocked");
        expect((await app.get("/properties", { method: "POST", body: "[1000010001]" })).status).toBe(503);
      }
      expect(existsSync(dbPath)).toBe(false); // nothing half-built at dbPath

      app.open();
      await app.ready;
      const res = await app.get("/health");
      expect(res.status).toBe(200);
      const body = (await res.json()) as any;
      expect(body.status).toBe("ready");
      expect(body.database.parcels).toBe(1);
      expect(body.database.phase).toBeNull();
      const rows = (await (await app.get("/properties", { method: "POST", body: "[1000010001]" })).json()) as any[];
      expect(rows.map((r) => r.Address)).toEqual(["1 TEST STREET"]);
      expect(existsSync(`${dbPath}.tmp`)).toBe(false);
    } finally {
      app.open();
      app.server.stop(true);
    }
  });

  test("a failed build keeps the old database and /health says why", async () => {
    oldDatabase(dbPath);
    const before = readFileSync(dbPath);
    const app = startWithStub("fail");
    try {
      await until(() => app.health.phase === "stub: blocked");
      expect(app.health.buildReason).toContain("schema version 1");
      app.open();
      await app.ready;
      const res = await app.get("/health");
      expect(res.status).toBe(503);
      const body = (await res.json()) as any;
      expect(body.status).toBe("error");
      expect(body.error).toBe("stub build failed");
      expect(readFileSync(dbPath).equals(before)).toBe(true);
      expect(existsSync(`${dbPath}.tmp`)).toBe(false);
    } finally {
      app.open();
      app.server.stop(true);
    }
  });

  test("a worker that dies without finishing is a failed build", async () => {
    const script = join(dir, "crash.ts");
    writeFileSync(script, "throw new Error('crashed');");
    await expect(buildInWorker(new URL(`file://${script}`), {}, () => {})).rejects.toThrow();
  });
});

describe("installDb swaps the database in atomically", () => {
  test("replaces the old database; no .tmp is left", async () => {
    oldDatabase(dbPath);
    const built = join(dir, "built.sqlite");
    await prepareDb(built);
    writeFileSync(`${dbPath}.tmp`, "left by a killed build");
    await installDb(built, dbPath);
    expect(readFileSync(dbPath).equals(readFileSync(built))).toBe(true);
    expect(existsSync(`${dbPath}.tmp`)).toBe(false);
  });

  test("creates the database's directory, and clears a killed build's leftovers next to the .tmp", async () => {
    const built = join(dir, "built.sqlite");
    await prepareDb(built);
    const target = join(dir, "volume", "locations.sqlite");
    await mkdir(join(dir, "volume"));
    for (const suffix of ["", "-journal", "-wal"]) writeFileSync(`${target}.tmp${suffix}`, "stale");
    await installDb(built, target);
    expect(readFileSync(target).equals(readFileSync(built))).toBe(true);
    for (const suffix of ["", "-journal", "-wal"]) expect(existsSync(`${target}.tmp${suffix}`)).toBe(false);
    await installDb(built, join(dir, "new", "dir", "locations.sqlite"));
    expect(existsSync(join(dir, "new", "dir", "locations.sqlite"))).toBe(true);
  });

  test.each([
    ["the copy fails (no built file)", (_built: string) => {}],
    ["the copy isn't a usable database", (built: string) => writeFileSync(built, "not a database")],
  ])("%s: the old database is kept, no .tmp is left", async (_name, makeBuilt) => {
    oldDatabase(dbPath);
    const before = readFileSync(dbPath);
    const built = join(dir, "built.sqlite");
    makeBuilt(built);
    await expect(installDb(built, dbPath)).rejects.toThrow("kept what was there");
    expect(existsSync(`${dbPath}.tmp`)).toBe(false);
    expect(readFileSync(dbPath).equals(before)).toBe(true);
  });
});
