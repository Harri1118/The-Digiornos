// Writes src/data/devProperties.ts: the 10 properties of a dev game, real NYC parcels exactly as the parcel
// API's POST /properties returns them, with the game state an online game would give them.
//
//   cd webapp && bun scripts/genDevProperties.ts <parcelAPI/db/locations.sqlite> <parcelAPI/data/locations.zip>
//
// The parcel comes from the parcel DB (read-only) through the parcel API's own JSON conversion (`toJSON`:
// the `parts` / `points` blobs decoded). LandUse, BldgClass, NumFloors, UnitsRes and YearBuilt come from
// the MapPLUTO .dbf in the ZIP (a database built before those columns existed doesn't have them): the .dbf
// is extracted to a temp dir, only these BBLs' records are decoded, and the dir is deleted. PropertyType
// is derived the way the parcel API does it (`derivePropertyType`).
//
// Who starts with which property is not decided here: `loadProperties` (entities/property/property.ts)
// deals them. `listed_at` below says which ones a game starts with (null) and which are on the market.
import { Database } from "bun:sqlite";
import { createReadStream } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { toJSON } from "../../parcelAPI/src/api/properties/api";
import type { PropertyDTO } from "../../parcelAPI/src/dto/property";
import { parcelProblem } from "../../parcelAPI/src/parse/address";
import { dbfNumber, dbfText, readDbf } from "../../parcelAPI/src/parse/mappluto";
import { derivePropertyType } from "../../parcelAPI/src/parse/propertyType";

const OUT = join(import.meta.dir, "../src/data/devProperties.ts");

// Game rules (src/game/rules.ts), repeated here so the generator never imports the file it writes
// (rules → property → devProperties). setup.test.ts checks the fixtures still agree with the rules.
const BURNT_WORTH = 0.25;
const INVEST_STEP = 5000;

type State = "intact" | "enhanced" | "burnt";
// The 10 parcels: every borough, 10 of the 11 property types, small outlines. `listed` = on the market
// since then (ISO time); null = a starting property.
const PICKS: { bbl: number; state: State; listed: string | null }[] = [
  { bbl: 1011270113, state: "intact", listed: null },                     // MN · One & two family homes
  { bbl: 3011660001, state: "enhanced", listed: null },                   // BK · Multi-family walk-up
  { bbl: 4007930069, state: "burnt", listed: null },                      // QN · Mixed residential + commercial
  { bbl: 2045500012, state: "intact", listed: null },                     // BX · Multi-family elevator
  { bbl: 1012630011, state: "intact", listed: null },                     // MN · Commercial & office
  { bbl: 4024400001, state: "intact", listed: "2026-11-11T14:05:00Z" },  // QN · Industrial & manufacturing
  { bbl: 5053160001, state: "intact", listed: "2026-11-11T14:20:00Z" },  // SI · Public facilities & institutions
  { bbl: 2031690020, state: "intact", listed: "2026-11-11T14:35:00Z" },  // BX · Open space & recreation
  { bbl: 3027890003, state: "intact", listed: "2026-11-11T14:50:00Z" },  // BK · Parking
  { bbl: 5047930032, state: "intact", listed: "2026-11-11T15:05:00Z" },  // SI · Vacant land
];

const [dbPath, zipPath] = process.argv.slice(2);
if (!dbPath || !zipPath) throw new Error("usage: bun scripts/genDevProperties.ts <locations.sqlite> <locations.zip>");
const bbls = PICKS.map((p) => p.bbl);

// The parcels, as /properties returns them.
const db = new Database(dbPath, { readonly: true });
const rows = db.query<PropertyDTO, number[]>(`SELECT * FROM properties WHERE BBL IN (${bbls.map(() => "?").join(", ")})`).all(...bbls);
db.close();
const parcels = new Map(rows.map((r) => [r.BBL, toJSON(r)]));
const missing = bbls.filter((b) => !parcels.has(b));
if (missing.length) throw new Error(`not in the parcel DB: ${missing.join(", ")}`);

// The PLUTO fields, as the importer reads them (parse/parse.ts).
type Pluto = { LandUse: string | null; BldgClass: string | null; NumFloors: number | null; UnitsRes: number | null; YearBuilt: number | null };
const pluto = new Map<number, Pluto>();
const dir = await mkdtemp(join(tmpdir(), "mappluto-"));
try {
  const dbfName = (await Bun.$`unzip -Z1 ${zipPath}`.text()).split("\n").find((n) => n.toLowerCase().endsWith(".dbf"));
  if (!dbfName) throw new Error(`${zipPath}: no .dbf`);
  await Bun.$`unzip -o -q ${zipPath} ${dbfName} -d ${dir}`;
  const dbf = await readDbf(createReadStream(join(dir, dbfName), { highWaterMark: 1 << 22 }));
  const field = (name: string) => dbf.fields.get(name) ?? (() => { throw new Error(`.dbf has no ${name}`); })();
  const f = { BBL: field("BBL"), LandUse: field("LandUse"), BldgClass: field("BldgClass"), NumFloors: field("NumFloors"), UnitsRes: field("UnitsRes"), YearBuilt: field("YearBuilt") };
  const wanted = new Set(bbls);
  for await (const record of dbf.records) {
    const bbl = dbfNumber(record, f.BBL);
    if (bbl === null || !wanted.has(Math.round(bbl))) continue;
    pluto.set(Math.round(bbl), {
      LandUse: dbfText(record, f.LandUse, "utf8"),
      BldgClass: dbfText(record, f.BldgClass, "utf8"),
      NumFloors: dbfNumber(record, f.NumFloors),
      UnitsRes: dbfNumber(record, f.UnitsRes),
      YearBuilt: dbfNumber(record, f.YearBuilt) || null, // PLUTO writes 0 for "unknown"
    });
    if (pluto.size === wanted.size) break;
  }
} finally {
  await rm(dir, { recursive: true, force: true });
}

const HEALTH_CODE: Record<State, string> = { intact: "HEALTH.INTACT", enhanced: "HEALTH.ENHANCED", burnt: "HEALTH.DISREPAIR" };
const R = (taxClass: string | null) => (taxClass?.startsWith("1") ? 0.06 : 0.45); // the API's assessment ratio

const entries = PICKS.map(({ bbl, state, listed }) => {
  const parcel = parcels.get(bbl)!;
  const p = pluto.get(bbl);
  if (!p) throw new Error(`${bbl}: not in MapPLUTO`);
  const problem = parcelProblem(parcel);
  if (problem) throw new Error(`${bbl} "${parcel.Address}": ${problem}`);
  const type = derivePropertyType({ ...p, curtaxclass: parcel.curtaxclass, AssessLand: parcel.AssessLand, AssessTot: parcel.AssessTot });
  // The right panel shows these: a dev property always has them.
  if (!parcel.Borough || !parcel.BoroCode) throw new Error(`${bbl}: no Borough / BoroCode`);
  if (p.LandUse === null || type.source !== "landuse") throw new Error(`${bbl}: no LandUse, so no PropertyType from it`);
  // The PLUTO fields go where the parcel API's table has them: after Shape_Area, before the shape.
  const fields = Object.entries(parcel).filter(([k]) => !(k in p) && k !== "PropertyType" && k !== "PropertyTypeSource");
  const at = fields.findIndex(([k]) => k === "shape_type");
  const details = Object.fromEntries([
    ...fields.slice(0, at),
    ...Object.entries({ ...p, PropertyType: type.type, PropertyTypeSource: type.source }),
    ...fields.slice(at),
  ]);

  // The game's price scale: market value / 100 (else AssessTot / the assessment ratio, else $10,000).
  const value = parcel.curmkttot ?? (parcel.AssessTot ? parcel.AssessTot / R(parcel.curtaxclass) : 1_000_000);
  const fullWorth = Math.round(value / 100);
  const worth = state === "burnt" ? Math.round(fullWorth * BURNT_WORTH) : fullWorth;
  // Enhanced = vested at least half its worth, in whole Invest steps.
  const vested = state === "enhanced" ? Math.ceil(worth / 2 / INVEST_STEP) * INVEST_STEP : 0;
  const game = {
    id: bbl,
    game_id: "DEV_GAME_ID",
    address: parcel.Address,
    owned_by: null,
    worth,
    status_health: HEALTH_CODE[state],
    details,
    listed_at: listed,
    vested,
    apy: state === "enhanced" ? 0.065 : 0,
    burns: state === "burnt" ? 1 : 0,
    foreclosed: false,
    on_auction: false,
  };
  return { game, label: `${parcel.Borough} · ${type.type}` };
});

// Field values as code: the outline on one line; DEV_GAME_ID and HEALTH.* as names.
const CODE = new Set(["DEV_GAME_ID", ...Object.values(HEALTH_CODE)]);
const value = (v: unknown) => (typeof v === "string" && CODE.has(v) ? v : JSON.stringify(v));
const block = (o: Record<string, unknown>, indent: string): string =>
  Object.entries(o)
    .map(([k, v]) => (k === "details" ? `${indent}details: {\n${block(v as Record<string, unknown>, indent + "  ")}\n${indent}},` : `${indent}${k}: ${value(v)},`))
    .join("\n");

const source = `// GENERATED by scripts/genDevProperties.ts: don't edit by hand. To regenerate (from webapp/):
//   bun scripts/genDevProperties.ts ../parcelAPI/db/locations.sqlite ../parcelAPI/data/locations.zip
// The 10 properties of a dev game: real NYC parcels, \`details\` exactly as the parcel API's /properties
// returns them, and the game state an online game would give them (worth = market value / 100).
// \`owned_by\` is set when a game deals them (loadProperties, entities/property/property.ts).
import { DEV_GAME_ID, HEALTH, type Property } from "@/entities/property/property";

// A function, so every game gets its own objects, and so DEV_GAME_ID and HEALTH (property.ts imports this
// file) are only read once property.ts has loaded.
export function devProperties(): Property[] {
  return [
${entries.map(({ game, label }) => `    // ${label}\n    {\n${block(game, "      ")}\n    },`).join("\n")}
  ];
}
`;
await Bun.write(OUT, source);
console.log(`wrote ${OUT} (${source.length.toLocaleString()} bytes)`);
for (const { game, label } of entries) console.log(`${game.id}  ${game.address.padEnd(26)} ${label.padEnd(38)} worth ${game.worth}`);
