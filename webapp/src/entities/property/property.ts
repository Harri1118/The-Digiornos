import { sampleAddresses, type SampleAddress } from "@/data/sampleAddresses";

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
  ZipCode: number | null;     // never null from the parcel API; a dev sample may have none
  AssessTot: number | null;   // assessed value, total
  AssessLand: number | null;  // assessed value, land only
  ExemptTot: number | null;   // exempt amount of the assessed value
  curmkttot: number | null;   // market value: the real price
  curtaxclass: string | null; // tax class: "1", "1A"-"1D", "2", "2A"-"2C", "3", "4"
  Latitude: number | null;    // a point inside the lot, WGS84 degrees
  Longitude: number | null;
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
  // Coming in the parcel API (optional until that change is on main):
  LandUse?: string;           // PLUTO land-use code
  BldgClass?: string;         // building class
  NumFloors?: number | null;
  UnitsRes?: number | null;   // residential units
  YearBuilt?: number | null;
  PropertyType?: string;      // one of 11 labels, e.g. "One & two family homes", "Multi-family walk-up", "Vacant land"
  PropertyTypeSource?: "landuse" | "bldgclass" | "taxclass" | "inferred"; // where PropertyType came from
};

export type Property = {
  id: number, // the BBL online; the sample's id in dev games
  game_id: string; // the game's id online; DEV_GAME_ID in dev games
  address: string;
  rawObj?: SampleAddress; // the sample address (dev games only)
  owned_by: string | null; // owner's player id (Player.id); null = unowned
  worth: number;
  status_health: HEALTH;
  // The parcel. Online it arrives after the game state (fetched by BBL, or with the event that dealt
  // the property): null until then, and the address shows as "BBL <n>".
  details: PropertyDetails | null;
  listed_at: string | null; // when it was put on the market; null = a starting property (and dev games)
  vested: number; // renovation money players have put into the property (Invest)
  apy: number;    // annual yield on `vested`, as a fraction (0.065 = 6.5%)
  burns: number;  // times it has been burnt; from the 4th burn on, the bank may foreclose
  foreclosed: boolean; // seized by the bank: no owner and off the market for good
  on_auction: boolean; // an auction is running: can't be sold, burnt or transferred until it closes
};

// Dev games are local: no server game id.
export const DEV_GAME_ID = "dev";

const SAMPLE_WORTH = 24500;

// How many starting properties I get, at most (fewer when many bots play).
const MY_STARTING = 10;
// How many sample addresses stay on the market at least, while there are enough.
const MIN_ON_MARKET = 5;

// Sample entries for dev games: only the addresses on the map. The sample also holds addresses that
// never geocoded (PO boxes, "0", intersection directions, street-only lines), which aren't places.
// Every other player gets one, and I get what's left after keeping 5 on the market (so there's
// something to buy): min(10, on the map − bots − 5) but at least 1. With more bots than that
// covers (over 38 with 39 on the map), the extra bots start with none. The rest is on the market.
export function loadProperties(meId: string, otherIds: string[]): Property[] {
  const onMap = sampleAddresses.filter((a) => a.location != null);
  const mine = Math.max(1, Math.min(MY_STARTING, onMap.length - otherIds.length - MIN_ON_MARKET));
  const owners = [...Array<string>(mine).fill(meId), ...otherIds];
  return onMap.map((a, i) => {
    // Every third property has renovation money in it, so the "vested" row has something to show.
    const vested = a.id % 3 === 0 ? 2000 + (a.id % 5) * 1500 : 0;
    return {
      id: a.id,
      game_id: DEV_GAME_ID,
      address: a.address,
      rawObj: a,
      owned_by: owners[i] ?? null,
      worth: SAMPLE_WORTH,
      status_health: HEALTH.INTACT,
      // What the sample has; the rest of the parcel is unknown (the samples aren't NYC tax lots).
      details: {
        BBL: a.id,
        BoroCode: null,
        Borough: null,
        Address: a.address,
        ZipCode: Number(a.parsed.zip?.slice(0, 5)) || null,
        AssessTot: SAMPLE_WORTH * 0.06, // class 1 is assessed at 6% of market value
        AssessLand: Math.round(SAMPLE_WORTH * 0.06 * 0.3),
        ExemptTot: null,
        curmkttot: null,
        curtaxclass: "1",
        Latitude: a.location?.latitude ?? null,
        Longitude: a.location?.longitude ?? null,
        XCoord: null,
        YCoord: null,
        Shape_Area: 1800 + (a.id % 7) * 350,
        shape_type: 0,
        bbox_xmin: null,
        bbox_ymin: null,
        bbox_xmax: null,
        bbox_ymax: null,
        num_parts: 0,
        num_points: 0,
        parts: null,
        points: null,
      },
      listed_at: null,
      vested,
      apy: vested ? 0.04 + (a.id % 4) * 0.0125 : 0,
      burns: 0,
      foreclosed: false,
      on_auction: false,
    };
  });
}
