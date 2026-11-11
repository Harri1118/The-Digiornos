import { sampleAddresses, type SampleAddress } from "@/data/sampleAddresses";

export enum HEALTH {
  INTACT = "Intact",
  ENHANCED = "Enhanced",
  DISREPAIR = "Disrepear",
}

// Parcel facts from the property database. Same field names as the backend's PropertyDTO
// (datacollection/src/dto/property.ts), so an API response can be copied in as is.
export type PropertyDetails = {
  Borough: string | null;     // MN, BX, BK, QN, SI
  ZipCode: number | null;
  curtaxclass: string | null; // tax class: "1", "1A"-"1D", "2", "2A"-"2C", "3", "4"
  AssessTot: number | null;   // assessed value, total
  AssessLand: number | null;  // assessed value, land only
  Shape_Area: number | null;  // lot size, square feet
};

export type Property = {
  id: number,
  address: string;
  rawObj?: SampleAddress; // the sample address (dev games); online properties come from the parcel API
  owned_by: string | null; // owner's player id (Player.id); null = unowned
  worth: number;
  status_health: HEALTH;
  details: PropertyDetails;
  vested: number; // renovation money players have put into the property (Invest)
  apy: number;    // annual yield on `vested`, as a fraction (0.065 = 6.5%)
  burns: number;  // times it has been burnt; from the 4th burn on, the bank may foreclose
  foreclosed: boolean; // seized by the bank: no owner and off the market for good
  on_auction: boolean; // an auction is running: can't be sold, burnt or transferred until it closes
};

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
      address: a.address,
      rawObj: a,
      owned_by: owners[i] ?? null,
      worth: SAMPLE_WORTH,
      status_health: HEALTH.INTACT,
      details: {
        Borough: null, // the sample addresses aren't in NYC
        ZipCode: Number(a.parsed.zip?.slice(0, 5)) || null,
        curtaxclass: "1",
        AssessTot: SAMPLE_WORTH * 0.06, // class 1 is assessed at 6% of market value
        AssessLand: Math.round(SAMPLE_WORTH * 0.06 * 0.3),
        Shape_Area: 1800 + (a.id % 7) * 350,
      },
      vested,
      apy: vested ? 0.04 + (a.id % 4) * 0.0125 : 0,
      burns: 0,
      foreclosed: false,
      on_auction: false,
    };
  });
}
