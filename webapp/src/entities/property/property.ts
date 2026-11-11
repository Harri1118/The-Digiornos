import { devProperties } from "@/data/devProperties";
import { byName } from "@/lib/names";

export enum HEALTH {
  INTACT = "Intact",
  ENHANCED = "Enhanced",
  DISREPAIR = "Disrepear",
}

// A parcel: one NYC tax lot as the parcel API serves it (its `PropertyJSON`: parcelAPI/src/dto/property.ts
// + api/properties/api.ts), passed through as is by the backend (POST /games/:id/parcels, live events).
// Same field names, so a response is used as is.
export type PropertyDetails = {
  BBL: number;                // borough(1) + block(5) + lot(4), e.g. 4002150015
  BoroCode: number | null;    // 1 Manhattan, 2 Bronx, 3 Brooklyn, 4 Queens, 5 Staten Island
  Borough: string | null;     // MN, BX, BK, QN, SI
  Address: string;            // e.g. "41-29 38 STREET"
  ZipCode: number | null;     // never null from the parcel API
  AssessTot: number | null;   // assessed value, total
  AssessLand: number | null;  // assessed value, land only
  ExemptTot: number | null;   // exempt amount of the assessed value
  curmkttot: number | null;   // market value: the real price
  curtaxclass: string | null; // tax class: "1", "1A"-"1D", "2", "2A"-"2C", "3", "4"
  Latitude: number;           // a point inside the lot, WGS84 degrees
  Longitude: number;
  XCoord: number | null;      // same point, NY State Plane (EPSG:2263), US feet
  YCoord: number | null;
  Shape_Area: number | null;  // lot size, square feet
  shape_type: number;         // 5 = polygon, 0 = no shape
  bbox_xmin: number | null;   // the outline's bounding box, NY State Plane feet
  bbox_ymin: number | null;
  bbox_xmax: number | null;
  bbox_ymax: number | null;
  num_parts: number;          // rings in the outline
  num_points: number;
  parts: number[] | null;              // where each ring starts in `points`
  points: [number, number][] | null;   // the outline, NY State Plane feet; each ring closes on its first point
  LandUse: string | null;     // PLUTO land-use category, "01"-"11"
  BldgClass: string | null;   // PLUTO building class, e.g. "A1", "D4", "V0"
  NumFloors: number | null;   // floors of the tallest building (0 = no building)
  UnitsRes: number | null;    // residential units
  YearBuilt: number | null;   // null when unknown
  PropertyType: string;       // one of 11 labels, e.g. "One & two family homes", "Multi-family walk-up", "Vacant land"
  PropertyTypeSource: "landuse" | "bldgclass" | "taxclass" | "inferred"; // where PropertyType came from
};

export type Property = {
  id: number, // the BBL
  game_id: string; // the game's id online; DEV_GAME_ID in dev games
  address: string;
  owned_by: string | null; // owner's player id (Player.id); null = unowned
  worth: number;
  status_health: HEALTH;
  // The parcel. Online it arrives after the game state (fetched by BBL, or with the event that dealt
  // the property): null until then, and the address shows as "BBL <n>".
  details: PropertyDetails | null;
  listed_at: string | null; // when it was put on the market; null = a starting property
  vested: number; // renovation money players have put into the property (Invest)
  apy: number;    // annual yield on `vested`, as a fraction (0.065 = 6.5%)
  burns: number;  // times it has been burnt; from the 4th burn on, the bank may foreclose
  foreclosed: boolean; // seized by the bank: no owner and off the market for good
  on_auction: boolean; // an auction is running: can't be sold, burnt or transferred until it closes
};

// Dev games are local: no server game id.
export const DEV_GAME_ID = "dev";

// Who starts with what in a dev game, by BBL (the properties are in data/devProperties.ts). Change these to
// deal differently; a property not dealt here is on the market.
const MY_START = [1011270113, 3011660001, 4007930069]; // you: a home, a walk-up (Enhanced), a mixed-use (burnt)
// One each for the first bots alphabetically; the other bots start with none.
const BOTS_START = [2045500012, 1012630011]; // an elevator building, an office

export function loadProperties(meId: string, others: readonly { id: string; name: string }[]): Property[] {
  const owner = new Map<number, string>(MY_START.map((bbl) => [bbl, meId]));
  byName(others).slice(0, BOTS_START.length).forEach((bot, i) => owner.set(BOTS_START[i]!, bot.id));
  return devProperties().map((p) => {
    const owned_by = owner.get(p.id) ?? null;
    // Dealt: a starting property. On the market since its listing time (now for a starting one nobody got,
    // e.g. with a single bot).
    const listed_at = owned_by ? null : p.listed_at ?? new Date().toISOString();
    return { ...p, owned_by, listed_at };
  });
}
