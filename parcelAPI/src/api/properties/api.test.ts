import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { MAX_AMOUNT, propertyRoutes, type PropertyJSON } from "./api";

// A tiny `properties` table: BBLs 1..20, each a one-ring triangle, on a line running east ~1 mile apart.
// 1..10 are cheap ($50) commercial lots; 11..20 houses getting cheaper eastwards (BBL 20 the cheapest house).
function testDb() {
  const db = new Database(":memory:");
  db.run("CREATE TABLE properties (BBL INTEGER PRIMARY KEY, Address TEXT, Latitude REAL, Longitude REAL, curmkttot INTEGER, curtaxclass TEXT, Shape_Area REAL, parts BLOB, points BLOB)");
  const parts = new Uint8Array(new Int32Array([0]).buffer);
  const points = new Uint8Array(new Float64Array([1, 2, 3, 4, 5, 6, 1, 2]).buffer);
  const insert = db.prepare("INSERT INTO properties VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)");
  for (let bbl = 1; bbl <= 20; bbl++) {
    const home = bbl > 10;
    insert.run(bbl, `${bbl} TEST STREET`, 40.7, -74 + bbl / 52.4, home ? 1_000_000 - bbl * 10_000 : 50, home ? "1" : "4", 2000, parts, points);
  }
  return db;
}

const routes = propertyRoutes(testDb());
const call = (query: string, body?: string) =>
  routes["/generateRandomSet"].POST(new Request(`http://x/generateRandomSet${query}`, { method: "POST", body }));

describe("POST /generateRandomSet", () => {
  test("returns `amount` different properties, none of the excluded ones", async () => {
    const res = await call("?amount=10", JSON.stringify([1, 2, 3, 4, 5]));
    expect(res.status).toBe(200);
    const rows = (await res.json()) as PropertyJSON[];
    const bbls = rows.map((r) => r.BBL);
    expect(bbls).toHaveLength(10);
    expect(new Set(bbls).size).toBe(10);
    expect(bbls.some((b) => b <= 5)).toBe(false);
  });

  test("works without a body", async () => {
    expect((await (await call("?amount=3")).json()) as unknown[]).toHaveLength(3);
  });

  test("returns fewer when the table runs out", async () => {
    const excluded = Array.from({ length: 18 }, (_, i) => i + 1);
    const rows = (await (await call("?amount=5", JSON.stringify(excluded))).json()) as PropertyJSON[];
    expect(rows.map((r) => r.BBL).sort((a, b) => a - b)).toEqual([19, 20]);
  });

  test("decodes the shape blobs to JSON numbers", async () => {
    const [row] = (await (await call("?amount=1")).json()) as PropertyJSON[];
    expect(row!.parts).toEqual([0]);
    expect(row!.points).toEqual([[1, 2], [3, 4], [5, 6], [1, 2]]);
  });

  test("rejects a missing or out-of-range amount", async () => {
    for (const q of ["", "?amount=0", "?amount=2.5", "?amount=abc", `?amount=${MAX_AMOUNT + 1}`]) {
      expect((await call(q)).status).toBe(400);
    }
  });

  test("CORS: a preflight is allowed, and responses carry the header", async () => {
    const pre = routes["/generateRandomSet"].OPTIONS();
    expect(pre.status).toBe(204);
    expect(pre.headers.get("Access-Control-Allow-Methods")).toContain("POST");
    expect((await call("?amount=1")).headers.get("Access-Control-Allow-Origin")).toBe("*");
    expect((await call("?amount=0")).headers.get("Access-Control-Allow-Origin")).toBe("*");
  });

  test("GET (and other methods) get 405 with Allow: POST", () => {
    const res = routes["/generateRandomSet"].GET();
    expect(res.status).toBe(405);
    expect(res.headers.get("Allow")).toBe("POST, OPTIONS");
  });

  test("rejects a body that isn't an array of whole numbers", async () => {
    for (const body of ["{", "{\"a\":1}", "[\"x\"]", "[1.5]"]) {
      expect((await call("?amount=1", body)).status).toBe(400);
    }
  });
});

const post = (path: string, query: string, body?: unknown) =>
  (routes as Record<string, { POST: (r: Request) => Promise<Response> }>)[path]!.POST(
    new Request(`http://x${path}${query}`, { method: "POST", body: body === undefined ? undefined : JSON.stringify(body) }),
  );

describe("POST /properties", () => {
  test("returns the asked-for properties in order, skipping unknown BBLs", async () => {
    const rows = (await (await post("/properties", "", [7, 999, 3])).json()) as PropertyJSON[];
    expect(rows.map((r) => r.BBL)).toEqual([7, 3]);
  });
  test("rejects an empty or invalid list", async () => {
    for (const body of [[], { a: 1 }, ["x"]]) expect((await post("/properties", "", body)).status).toBe(400);
  });
});

describe("POST /startingProperties", () => {
  test("any type of property: the cheapest near the spot, even if it isn't a house", async () => {
    const rows = (await (await post("/startingProperties", "?amount=3&minMiles=0.5&radiusMiles=0.5", { exclude: range(11, 20) })).json()) as PropertyJSON[];
    expect(rows).toHaveLength(3);
    expect(rows.every((r) => r.BBL <= 10)).toBe(true);
  });
  test("keeps away from other players' starts and never repeats them", async () => {
    const rows = (await (await post("/startingProperties", "?amount=1&minMiles=4&radiusMiles=5", { keepAwayFrom: [20] })).json()) as PropertyJSON[];
    expect(rows).toHaveLength(1);
    expect(rows[0]!.BBL).toBeLessThanOrEqual(16); // 20 is excluded, and 17-19 are within 4 miles of it
  });
  test("validates amount and the body", async () => {
    expect((await post("/startingProperties", "?amount=0")).status).toBe(400);
    expect((await post("/startingProperties", "?amount=1", [1, 2])).status).toBe(400);
    expect((await post("/startingProperties", "?amount=1", { exclude: ["x"] })).status).toBe(400);
  });
});

// The same table plus parcels that should never have reached the database: the cheapest of all, so the
// starting-property search lands on them first.
function dbWithInvalidRows() {
  const db = testDb();
  const insert = db.prepare("INSERT INTO properties VALUES (?, ?, ?, ?, ?, ?, ?, NULL, NULL)");
  insert.run(101, "BROADWAY", 40.7, -74 + 1.5 / 52.4, 1, "4", 2000);         // no house number
  insert.run(102, "38 STREET", 40.7, -74 + 5.5 / 52.4, 1, "4", 2000);        // a street, no house number
  insert.run(103, "A AND B", 40.7, -74 + 12.5 / 52.4, 1, "4", 2000);         // an intersection
  insert.run(104, "560 SENECA AVENUE", null, null, 1, "4", 2000);            // no coordinates
  insert.run(105, "", 40.7, -74 + 18.5 / 52.4, 1, "4", 2000);                // empty
  return db;
}
const INVALID = [101, 102, 103, 104, 105];
const withInvalid = propertyRoutes(dbWithInvalidRows());
const postInvalid = (path: string, query: string, body?: unknown) =>
  (withInvalid as Record<string, { POST: (r: Request) => Promise<Response> }>)[path]!.POST(
    new Request(`http://x${path}${query}`, { method: "POST", body: body === undefined ? undefined : JSON.stringify(body) }),
  );
function range(from: number, to: number) {
  return Array.from({ length: to - from + 1 }, (_, i) => from + i);
}

describe("invalid parcels in the database are replaced, never returned", () => {
  test("/generateRandomSet: all 20 valid ones, none of the 5 invalid ones", async () => {
    for (let i = 0; i < 10; i++) {
      const rows = (await (await postInvalid("/generateRandomSet", "?amount=20")).json()) as PropertyJSON[];
      expect(rows.map((r) => r.BBL).sort((a, b) => a - b)).toEqual(range(1, 20));
    }
  });
  test("/generateRandomSet: replacements respect the excluded BBLs", async () => {
    const rows = (await (await postInvalid("/generateRandomSet", "?amount=5", range(1, 15))).json()) as PropertyJSON[];
    expect(rows.map((r) => r.BBL).sort((a, b) => a - b)).toEqual(range(16, 20));
  });
  test("/startingProperties: the invalid cheapest parcels are skipped, and the amount is still met", async () => {
    for (let i = 0; i < 10; i++) {
      const rows = (await (await postInvalid("/startingProperties", "?amount=4&minMiles=3&radiusMiles=1")).json()) as PropertyJSON[];
      expect(rows).toHaveLength(4);
      expect(rows.some((r) => INVALID.includes(r.BBL))).toBe(false);
    }
  });
  test("/properties returns what's stored, even an invalid row", async () => {
    const rows = (await (await postInvalid("/properties", "", [101, 1])).json()) as PropertyJSON[];
    expect(rows.map((r) => r.BBL)).toEqual([101, 1]);
  });
});
