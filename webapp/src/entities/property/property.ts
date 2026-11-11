import { sampleAddresses, type SampleAddress } from "@/data/sampleAddresses";
import { defaultPlayer, loadOtherPlayers } from "../player/player";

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
  rawObj: SampleAddress;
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

// Sample entries until the backend sends them: every address, with the first ten on the map owned
// by the default player and the next eight by one other player each.
export function loadProperties(): Property[] {
  const owners = [...Array<string>(10).fill(defaultPlayer().id), ...loadOtherPlayers().map((p) => p.id)];
  let mapped = 0;
  return sampleAddresses.map((a) => {
    // Every third property has renovation money in it, so the "vested" row has something to show.
    const vested = a.id % 3 === 0 ? 2000 + (a.id % 5) * 1500 : 0;
    return {
      id: a.id,
      address: a.address,
      rawObj: a,
      owned_by: a.location != null ? owners[mapped++] ?? null : null,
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
