import type { Database } from "bun:sqlite";
import type { PropertyDTO } from "../../dto/property";
import { parcelProblem } from "../../parse/address";
import { buildHomeIndex, pickStartingHomes, type HomeRow } from "./starting";

// A property as the API sends it: PropertyDTO with the shape blobs decoded, since JSON has no binary.
export type PropertyJSON = Omit<PropertyDTO, "parts" | "points"> & {
  parts: number[] | null;            // index in `points` where each ring starts
  points: [number, number][] | null; // [x, y], NY State Plane US feet; each ring closes on its first point
};

export const MAX_AMOUNT = 1000;
export const MAX_STARTING = 20;

// CORS: any site may call this read-only API from a browser (e.g. the webapp on another origin).
// A JSON POST is "non-simple", so browsers send an OPTIONS preflight first; it gets these headers too.
export const CORS_HEADERS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "POST, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type",
  "Access-Control-Max-Age": "86400",
};

const json = (body: unknown, status = 200) => Response.json(body, { status, headers: CORS_HEADERS });
const error = (status: number, message: string) => json({ error: message }, status);
// Any other method: 405 with the methods that do work.
const methodNotAllowed = (usage: string) => () =>
  new Response(JSON.stringify({ error: `Use ${usage}` }), {
    status: 405,
    headers: { ...CORS_HEADERS, "Content-Type": "application/json", Allow: "POST, OPTIONS" },
  });
// The same method table for every route: POST does the work, OPTIONS answers CORS preflights, the rest get 405.
const postOnly = (usage: string, POST: (req: Request) => Promise<Response>) => ({
  POST,
  OPTIONS: () => new Response(null, { status: 204, headers: CORS_HEADERS }),
  GET: methodNotAllowed(usage),
  PUT: methodNotAllowed(usage),
  PATCH: methodNotAllowed(usage),
  DELETE: methodNotAllowed(usage),
});

// The request body as JSON, or `fallback` when it's empty. Throws on invalid JSON.
async function bodyJSON(req: Request, fallback: unknown): Promise<unknown> {
  const text = await req.text();
  return text.trim() ? JSON.parse(text) : fallback;
}

const isBblList = (v: unknown): v is number[] => Array.isArray(v) && v.every((k) => Number.isSafeInteger(k));

function decodeParts(blob: Uint8Array | null): number[] | null {
  if (!blob) return null;
  const view = new DataView(blob.buffer, blob.byteOffset, blob.byteLength);
  return Array.from({ length: blob.byteLength / 4 }, (_, i) => view.getInt32(i * 4, true));
}

function decodePoints(blob: Uint8Array | null): [number, number][] | null {
  if (!blob) return null;
  const view = new DataView(blob.buffer, blob.byteOffset, blob.byteLength);
  return Array.from({ length: blob.byteLength / 16 }, (_, i) => [view.getFloat64(i * 16, true), view.getFloat64(i * 16 + 8, true)]);
}

export const toJSON = (p: PropertyDTO): PropertyJSON => ({ ...p, parts: decodeParts(p.parts), points: decodePoints(p.points) });

// Up to `amount` different BBLs from `all`, in random order, skipping `exclude`.
function sample(all: Float64Array, amount: number, exclude: Set<number>): number[] {
  const available = all.length - all.reduce((n, bbl) => n + (exclude.has(bbl) ? 1 : 0), 0);
  if (available <= amount * 2) {
    // Few left to pick from: shuffle what's left instead of drawing (draws would mostly miss).
    const left = Array.from(all).filter((bbl) => !exclude.has(bbl));
    for (let i = left.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [left[i], left[j]] = [left[j]!, left[i]!];
    }
    return left.slice(0, amount);
  }
  const picked = new Set<number>();
  while (picked.size < amount) {
    const bbl = all[Math.floor(Math.random() * all.length)]!;
    if (!exclude.has(bbl)) picked.add(bbl);
  }
  return [...picked];
}

// Routes for Bun.serve. All POST (the keys go in a JSON body; fetch() can't send a body with GET):
//   POST /generateRandomSet?amount=N    body: [BBLs to leave out] (optional)
//     → N random properties (fewer only when the table runs out).
//   POST /properties                    body: [BBLs]
//     → those properties (unknown BBLs are skipped), in the order asked.
//   POST /startingProperties?amount=N&minMiles=3&radiusMiles=1
//     body: { exclude?: [BBLs], keepAwayFrom?: [BBLs of the other players' starts] } (optional)
//     → N starting properties: each the cheapest property (any type) within radiusMiles of a random
//       spot at least minMiles from every other start (relaxed if the city runs out of room).
// Every result is a JSON array of PropertyJSON. The two random routes re-check every pick with the
// importer's validator (parse/address.ts) and replace an invalid one with a new pick; /properties
// returns what's stored.
export function propertyRoutes(db: Database) {
  // Rows for these BBLs, in the order given.
  const byBbls = (bbls: number[]): PropertyJSON[] => {
    if (bbls.length === 0) return [];
    const rows = db
      .query<PropertyDTO, number[]>(`SELECT * FROM properties WHERE BBL IN (${bbls.map(() => "?").join(", ")})`)
      .all(...bbls);
    const found = new Map(rows.map((r) => [r.BBL, r]));
    return bbls.flatMap((bbl) => (found.has(bbl) ? [toJSON(found.get(bbl)!)] : []));
  };

  // `amount` valid properties: asks `pick` for BBLs (never one already tried) until it has enough or
  // `pick` has none left. An invalid row (only possible in a database built by other means) is logged
  // and replaced, never returned.
  const validPicks = (amount: number, exclude: Set<number>, pick: (n: number, exclude: Set<number>, valid: PropertyJSON[]) => number[]) => {
    const valid: PropertyJSON[] = [];
    while (valid.length < amount) {
      const bbls = pick(amount - valid.length, exclude, valid);
      if (bbls.length === 0) break;
      for (const bbl of bbls) exclude.add(bbl);
      for (const p of byBbls(bbls)) {
        const problem = parcelProblem(p);
        if (problem) console.warn(`[api] replaced invalid parcel ${p.BBL} "${p.Address}": ${problem}`);
        else valid.push(p);
      }
    }
    return valid;
  };

  // The properties that can be starting properties, with a grid for "cheapest near here" (built once).
  const homes = buildHomeIndex(
    db.query<HomeRow, []>("SELECT BBL, Latitude, Longitude, curmkttot, Shape_Area FROM properties WHERE Latitude IS NOT NULL").all(),
  );

  // Every BBL, loaded once (~856k numbers, ~7 MB). Picking from memory is far faster than
  // ORDER BY RANDOM(), which would read the whole 250 MB table on every request.
  const allBbls = Float64Array.from(db.query<{ BBL: number }, []>("SELECT BBL FROM properties").all(), (r) => r.BBL);

  return {
    "/generateRandomSet": postOnly("POST /generateRandomSet?amount=N (body: JSON array of BBLs to leave out)", async (req: Request) => {
        const amountParam = new URL(req.url).searchParams.get("amount");
        const amount = Number(amountParam);
        if (!amountParam || !Number.isInteger(amount) || amount < 1 || amount > MAX_AMOUNT) {
          return error(400, `amount must be a whole number from 1 to ${MAX_AMOUNT}`);
        }

        let exclude: unknown;
        try {
          exclude = await bodyJSON(req, []);
        } catch {
          exclude = null;
        }
        if (!isBblList(exclude)) return error(400, "body must be a JSON array of BBLs to leave out, e.g. [4002150015]");
        return json(validPicks(amount, new Set(exclude), (n, skip) => sample(allBbls, n, skip)));
    }),

    "/properties": postOnly("POST /properties (body: JSON array of BBLs)", async (req: Request) => {
      let bbls: unknown;
      try {
        bbls = await bodyJSON(req, null);
      } catch {
        bbls = null;
      }
      if (!isBblList(bbls) || bbls.length === 0 || bbls.length > MAX_AMOUNT) {
        return error(400, `body must be a JSON array of 1 to ${MAX_AMOUNT} BBLs, e.g. [4002150015]`);
      }
      return json(byBbls([...new Set(bbls)]));
    }),

    "/startingProperties": postOnly("POST /startingProperties?amount=N (body: { exclude?: [BBLs], keepAwayFrom?: [BBLs] })", async (req: Request) => {
      const params = new URL(req.url).searchParams;
      const amount = Number(params.get("amount") ?? 1);
      const minMiles = Number(params.get("minMiles") ?? 3);
      const radiusMiles = Number(params.get("radiusMiles") ?? 1);
      if (!Number.isInteger(amount) || amount < 1 || amount > MAX_STARTING) return error(400, `amount must be a whole number from 1 to ${MAX_STARTING}`);
      if (!(minMiles >= 0 && minMiles <= 20) || !(radiusMiles > 0 && radiusMiles <= 5)) {
        return error(400, "minMiles must be 0–20 and radiusMiles above 0 and at most 5");
      }
      let body: unknown;
      try {
        body = await bodyJSON(req, {});
      } catch {
        body = null;
      }
      const { exclude = [], keepAwayFrom = [] } = (body && typeof body === "object" && !Array.isArray(body) ? body : { exclude: null }) as Record<string, unknown>;
      if (!isBblList(exclude) || !isBblList(keepAwayFrom)) {
        return error(400, "body must be { exclude?: [BBLs], keepAwayFrom?: [BBLs] }");
      }
      // Where the other players started (any property, not only homes).
      const away = byBbls([...new Set(keepAwayFrom)]).map((p) => [p.Latitude, p.Longitude] as [number, number]);
      const starts = validPicks(amount, new Set([...exclude, ...keepAwayFrom]), (n, skip, valid) =>
        pickStartingHomes(homes, {
          amount: n, minMiles, radiusMiles, exclude: skip,
          // ...and from the starts already picked here.
          keepAwayFrom: [...away, ...valid.map((p) => [p.Latitude, p.Longitude] as [number, number])],
        }).map((i) => homes.bbl[i]!),
      );
      return json(starts);
    }),
  };
}
