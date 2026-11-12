import { describe, expect, test } from "bun:test";
import { HEALTH } from "@/entities/property/property";
import type { DevProperty, Parcel } from "@/online/api";
import { cleanDevProperties, dealDevProperties } from "./devDeal";
import { loadDevProperties, resetClock, saveDevProperties } from "./setup";

const LISTED = "2026-11-11T10:00:00Z";
// A GET /dev/properties item (the parcel cut down to what the deal reads).
function dev(bbl: number, state: DevProperty["state"]): DevProperty {
  const parcel = { BBL: bbl, Address: `${bbl} TEST STREET`, Latitude: 40.7, Longitude: -73.9 } as Parcel;
  return {
    bbl, owner_player_id: null, worth: 10_000, health: state === "destroyed" ? "burnt" : "intact",
    listed_at: state === "vacant" ? LISTED : null, vested: 0, apy: 0, burns: state === "destroyed" ? 1 : 0,
    foreclosed: false, on_auction: false, state, parcel,
  };
}
// The backend's order: owned and destroyed ones mixed in with vacant ones.
const LIST = [
  dev(1, "destroyed"), dev(2, "owned"), dev(3, "vacant"), dev(4, "owned"), dev(5, "destroyed"),
  dev(6, "vacant"), dev(7, "owned"), dev(8, "destroyed"), dev(9, "vacant"), dev(10, "owned"),
];
// Not alphabetical on purpose: the deal goes by name.
const BOTS = [
  { id: "p-silvio", name: "Silvio Dante" },
  { id: "p-adriana", name: "Adriana La Cerva" },
  { id: "p-aj", name: "A.J. Soprano" },
  { id: "p-paulie", name: "Paulie Walnuts" },
];

describe("dealDevProperties", () => {
  const dealt = dealDevProperties(LIST, "me", BOTS);
  const ownerOf = (bbl: number) => dealt.find((p) => p.id === bbl)!.owned_by;

  test("every third dealt one to me, owned ones first; the rest round-robin across the bots alphabetically", () => {
    // Dealt order: owned 2, 4, 7, 10, then destroyed 1, 5, 8.
    expect([2, 4, 7, 10, 1, 5, 8].map(ownerOf)).toEqual(["me", "p-adriana", "p-aj", "me", "p-paulie", "p-silvio", "me"]);
    expect(dealt.filter((p) => p.owned_by === "me")).toHaveLength(3); // about a third of 7
  });

  test("vacant ones stay on the market since their listing time; dealt ones are starting properties", () => {
    for (const bbl of [3, 6, 9]) expect(dealt.find((p) => p.id === bbl)).toMatchObject({ owned_by: null, listed_at: LISTED });
    expect(dealt.filter((p) => p.owned_by !== null).every((p) => p.listed_at === null)).toBe(true);
  });

  test("mapped like an online property: the dev game id, the parcel as details, burnt = Disrepair", () => {
    expect(dealt.map((p) => p.id)).toEqual(LIST.map((p) => p.bbl)); // the backend's order
    const burnt = dealt.find((p) => p.id === 1)!;
    expect(burnt).toMatchObject({ game_id: "dev", address: "1 TEST STREET", status_health: HEALTH.DISREPAIR, burns: 1, worth: 10_000 });
    expect(burnt.details).toBe(LIST[0]!.parcel);
  });

  test("one bot: it gets every dealt property that isn't mine", () => {
    const one = dealDevProperties(LIST, "me", [BOTS[0]!]);
    expect(one.filter((p) => p.owned_by === "p-silvio")).toHaveLength(4);
    expect(one.filter((p) => p.owned_by === "me")).toHaveLength(3);
  });
});

describe("cleanDevProperties (the deal stored with the game)", () => {
  const dealt = dealDevProperties(LIST, "me", BOTS);
  const ids = ["me", ...BOTS.map((b) => b.id)];

  test("kept when every owner is playing", () => {
    expect(cleanDevProperties(JSON.parse(JSON.stringify(dealt)), ids)).toEqual(dealt);
  });

  test("dropped when it doesn't fit the game: someone else's owner, no parcel point, nothing stored", () => {
    expect(cleanDevProperties(dealt, ["me"])).toBeNull(); // the bots aren't in this game
    expect(cleanDevProperties([{ ...dealt[0], details: null }], ids)).toBeNull();
    expect(cleanDevProperties([], ids)).toBeNull();
    expect(cleanDevProperties(null, ids)).toBeNull();
    expect(cleanDevProperties("garbage", ids)).toBeNull();
  });

  test("stored with the game; Start game on the menu clears it (a new set is fetched)", () => {
    const store = new Map<string, string>();
    const saved = globalThis.localStorage;
    globalThis.localStorage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) } as unknown as Storage;
    try {
      saveDevProperties(dealt);
      expect(cleanDevProperties(loadDevProperties(), ids)).toEqual(dealt); // a reload
      resetClock();
      expect(loadDevProperties()).toBeNull();
    } finally {
      globalThis.localStorage = saved;
    }
  });
});
