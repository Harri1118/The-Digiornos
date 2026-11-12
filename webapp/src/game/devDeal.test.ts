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
    listed_at: state === "vacant" ? LISTED : null, vested: 0, uninsured: 0, apy: 0, burns: state === "destroyed" ? 1 : 0,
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

const NOW = Date.parse("2026-11-11T12:00:00Z");
const NOW_ISO = new Date(NOW).toISOString();

describe("dealDevProperties: one starting property each", () => {
  const dealt = dealDevProperties(LIST, "me", BOTS, NOW);
  const ownerOf = (bbl: number) => dealt.find((p) => p.id === bbl)!.owned_by;
  const ownedBy = (deal: typeof dealt, id: string) => deal.filter((p) => p.owned_by === id);

  test("me: exactly one, an intact (owned) one even when a burnt one comes first in the list", () => {
    expect(ownedBy(dealt, "me").map((p) => p.id)).toEqual([2]);
    expect(ownedBy(dealt, "me")[0]!.status_health).toBe(HEALTH.INTACT);
  });

  test("bots: one each, alphabetically, owned ones before destroyed ones", () => {
    // Starts: owned 2, 4, 7, 10, then destroyed 1, 5, 8. Me, then Adriana, A.J., Paulie, Silvio.
    expect([4, 7, 10, 1].map(ownerOf)).toEqual(["p-adriana", "p-aj", "p-paulie", "p-silvio"]);
    for (const bot of BOTS) expect(ownedBy(dealt, bot.id)).toHaveLength(1);
    expect(dealt.find((p) => p.id === 1)).toMatchObject({ owned_by: "p-silvio", status_health: HEALTH.DISREPAIR }); // bots can start burnt
  });

  test("leftover starts go on the market now, unowned, keeping their health (burnt stays burnt)", () => {
    for (const bbl of [5, 8]) {
      expect(dealt.find((p) => p.id === bbl)).toMatchObject({ owned_by: null, listed_at: NOW_ISO, status_health: HEALTH.DISREPAIR, burns: 1 });
    }
  });

  test("vacant ones stay on the market since their listing time; starting properties are never listed", () => {
    for (const bbl of [3, 6, 9]) expect(dealt.find((p) => p.id === bbl)).toMatchObject({ owned_by: null, listed_at: LISTED });
    expect(dealt.filter((p) => p.owned_by !== null).every((p) => p.listed_at === null)).toBe(true);
  });

  test("fewer starts than players: the last bots (alphabetically) start with none", () => {
    const few = dealDevProperties([dev(1, "destroyed"), dev(2, "vacant"), dev(3, "owned")], "me", BOTS, NOW);
    expect(few.map((p) => p.owned_by)).toEqual(["p-adriana", null, "me"]);
  });

  test("only burnt ones to start with: I get one of those", () => {
    const burnt = dealDevProperties([dev(1, "destroyed"), dev(2, "destroyed")], "me", BOTS, NOW);
    expect(burnt.map((p) => p.owned_by)).toEqual(["me", "p-adriana"]);
  });

  test("one bot: one each, the other five starts on the market", () => {
    const one = dealDevProperties(LIST, "me", [BOTS[0]!], NOW);
    expect(ownedBy(one, "me")).toHaveLength(1);
    expect(ownedBy(one, "p-silvio")).toHaveLength(1);
    expect(one.filter((p) => p.owned_by === null && p.listed_at === NOW_ISO)).toHaveLength(5);
  });

  test("mapped like an online property: the dev game id, the parcel as details, burnt = Disrepair", () => {
    expect(dealt.map((p) => p.id)).toEqual(LIST.map((p) => p.bbl)); // the backend's order
    const burnt = dealt.find((p) => p.id === 1)!;
    expect(burnt).toMatchObject({ game_id: "dev", address: "1 TEST STREET", status_health: HEALTH.DISREPAIR, burns: 1, worth: 10_000 });
    expect(burnt.details).toBe(LIST[0]!.parcel);
  });
});

describe("cleanDevProperties (the deal stored with the game)", () => {
  const dealt = dealDevProperties(LIST, "me", BOTS, NOW);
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

  test("dropped when a player owns more than one: a deal from the old every-third rule is re-dealt", () => {
    const old = dealt.map((p) => (p.id === 3 || p.id === 6 ? { ...p, owned_by: "me", listed_at: null } : p));
    expect(cleanDevProperties(old, ids)).toBeNull();
    expect(cleanDevProperties(dealt.map((p) => (p.id === 5 ? { ...p, owned_by: "p-aj" } : p)), ids)).toBeNull();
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
