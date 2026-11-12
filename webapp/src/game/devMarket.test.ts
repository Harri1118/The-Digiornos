import { describe, expect, test } from "bun:test";
import { DEV_GAME_ID, HEALTH, type Property } from "@/entities/property/property";
import type { DevProperty, Parcel } from "@/online/api";
import { applyMarketChange, DEV_MARKET, isListing, marketCanTick, marketTick, planTick } from "./devMarket";
import type { GameState } from "./rules";

const NOW = Date.parse("2026-11-11T12:00:00Z");
const minutesAgo = (m: number) => new Date(NOW - m * 60_000).toISOString();
// rng() = 0 rolls the minimum (remove 1, add 1); 0.999 the maximum (remove 2, add 3).
const MIN = () => 0;
const MAX = () => 0.999;

function property(id: number, changes: Partial<Property> = {}): Property {
  return {
    id, game_id: DEV_GAME_ID, address: `${id} TEST STREET`, owned_by: null, worth: 10_000, status_health: HEALTH.INTACT,
    details: null, listed_at: minutesAgo(1), vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...changes,
  };
}
// A GET /dev/properties?state=vacant item.
function vacant(bbl: number): DevProperty {
  const parcel = { BBL: bbl, Address: `${bbl} NEW STREET`, Latitude: 40.7, Longitude: -73.9 } as Parcel;
  return {
    bbl, owner_player_id: null, worth: 20_000, health: "intact", listed_at: "2020-01-01T00:00:00Z", vested: 0, uninsured: 0, apy: 0,
    burns: 0, foreclosed: false, on_auction: false, state: "vacant", parcel,
  };
}
function game(properties: Property[], changes: Partial<GameState> = {}): GameState {
  return { meId: "me", players: [], properties, news: [], crews: [], crewInvites: [], started: true, ...changes };
}
const ids = (s: GameState) => s.properties.map((p) => p.id);
const listings = (n: number, from = 1000) => Array.from({ length: n }, (_, i) => property(from + i, { listed_at: minutesAgo(n - i) }));

describe("marketTick", () => {
  test("adds the fetched parcels as unowned listings since now, with the real loop's news", () => {
    const { state, change } = marketTick(game([property(1, { owned_by: "me" })]), [vacant(7), vacant(8)], 1, NOW);
    expect(change.added.map((p) => p.id)).toEqual([7, 8]);
    const added = state.properties.find((p) => p.id === 7)!;
    expect(added).toMatchObject({ owned_by: null, listed_at: new Date(NOW).toISOString(), worth: 20_000, address: "7 NEW STREET", game_id: DEV_GAME_ID });
    expect(added.details?.BBL).toBe(7);
    expect(state.news.map((n) => [n.kind, n.text])).toEqual([["market", "2 new properties hit the market."]]);

    const one = marketTick(game([]), [vacant(9)], 1, NOW);
    expect(one.state.news.at(-1)?.text).toBe("1 new property hit the market.");
    expect(marketTick(game([]), [], 1, NOW).state.news).toEqual([]); // nothing added: no news
  });

  test("removes 1–2 unsold listings, the oldest first (no listing time = oldest)", () => {
    const old = property(1, { listed_at: minutesAgo(30) });
    const older = property(2, { listed_at: minutesAgo(60) });
    const soldBack = property(3, { listed_at: null });
    const fresh = property(4, { listed_at: minutesAgo(1) });
    const s = game([old, fresh, older, soldBack]);
    expect(marketTick(s, [], 1, NOW).change.removed).toEqual([3]);
    expect(marketTick(s, [], 2, NOW).change.removed).toEqual([3, 2]);
    expect(ids(marketTick(s, [], 2, NOW).state)).toEqual([1, 4]);
  });

  test("never takes anyone's property, a foreclosed one or one on auction", () => {
    const s = game([
      property(1, { owned_by: "me", listed_at: minutesAgo(99) }),
      property(2, { owned_by: "p-silvio", listed_at: null }),
      property(3, { foreclosed: true, listed_at: null }),
      property(4, { owned_by: "me", on_auction: true, listed_at: null }),
      property(5, { listed_at: minutesAgo(5) }),
    ]);
    const { change } = marketTick(s, [], 2, NOW);
    expect(change.removed).toEqual([5]);
    // Only owned ones: nothing to remove.
    expect(marketTick(game([property(1, { owned_by: "me" })]), [], 2, NOW).change.removed).toEqual([]);
  });

  test("never adds a BBL already in the game (or twice)", () => {
    const s = game([property(1, { owned_by: "me" }), property(2)]);
    const { change, state } = marketTick(s, [vacant(1), vacant(2), vacant(3), vacant(3)], 1, NOW);
    expect(change.added.map((p) => p.id)).toEqual([3]);
    expect(new Set(ids(state)).size).toBe(state.properties.length);
    // A removed listing that comes back in the same tick stays out (it was in the game this tick).
    expect(marketTick(game([property(5)]), [vacant(5)], 1, NOW).change).toEqual({ added: [], removed: [5] });
  });

  test("the cap: none added while the market holds CAP; else filled up to CAP after the removals", () => {
    const owned = property(1, { owned_by: "me" });
    const full = marketTick(game([owned, ...listings(DEV_MARKET.CAP)]), [vacant(7), vacant(8), vacant(9)], 2, NOW);
    expect(full.change.added).toEqual([]);
    expect(full.change.removed).toHaveLength(2);
    // 29 − 1 removed = 28: room for 2 of the 3.
    const almost = marketTick(game(listings(DEV_MARKET.CAP - 1)), [vacant(7), vacant(8), vacant(9)], 1, NOW);
    expect(almost.change.added.map((p) => p.id)).toEqual([7, 8]);
    expect(almost.state.properties.filter(isListing)).toHaveLength(DEV_MARKET.CAP);
  });

  test("ticked repeatedly, the market grows to the cap and never goes past it", () => {
    let seed = 42; // a seeded rng (LCG), so the run is the same every time
    const rng = () => (seed = (seed * 1_664_525 + 1_013_904_223) % 2 ** 32) / 2 ** 32;
    let s = game([property(1, { owned_by: "me" }), ...listings(3)]);
    let next = 5000;
    let most = 0;
    for (let i = 0; i < 300; i++) {
      const plan = planTick(s.properties, rng);
      const fetched = Array.from({ length: plan.fetch }, () => vacant(next++));
      s = marketTick(s, fetched, plan.remove, NOW + i * DEV_MARKET.TICK_MS).state;
      const n = s.properties.filter(isListing).length;
      expect(n).toBeLessThanOrEqual(DEV_MARKET.CAP);
      most = Math.max(most, n);
    }
    expect(most).toBe(DEV_MARKET.CAP);
    expect(s.properties.find((p) => p.id === 1)?.owned_by).toBe("me");
  });
});

describe("planTick", () => {
  test("remove 1–2 (no more than there are), fetch 1–3: never past the cap after the removals, 0 at it", () => {
    expect(planTick(listings(5), MIN)).toEqual({ remove: DEV_MARKET.REMOVE_MIN, fetch: DEV_MARKET.ADD_MIN });
    expect(planTick(listings(5), MAX)).toEqual({ remove: DEV_MARKET.REMOVE_MAX, fetch: DEV_MARKET.ADD_MAX });
    expect(planTick([], MAX)).toEqual({ remove: 0, fetch: 3 });
    expect(planTick(listings(1), MAX)).toEqual({ remove: 1, fetch: 3 });
    expect(planTick(listings(DEV_MARKET.CAP - 1), MIN)).toEqual({ remove: 1, fetch: 1 });
    expect(planTick(listings(DEV_MARKET.CAP - 1), MAX)).toEqual({ remove: 2, fetch: 3 });
    expect(planTick(listings(DEV_MARKET.CAP), MAX)).toEqual({ remove: 2, fetch: 0 });
    expect(planTick(listings(DEV_MARKET.CAP + 5), MAX).fetch).toBe(0);
    // Owned ones don't count toward the cap, and never come off.
    expect(planTick(listings(DEV_MARKET.CAP).map((p) => ({ ...p, owned_by: "me" })), MAX)).toEqual({ remove: 0, fetch: 3 });
  });
});

describe("stop conditions", () => {
  test("ticks only while the game is in progress: not Offline, not once over", () => {
    expect(marketCanTick({ started: true })).toBe(true);
    expect(marketCanTick({ started: undefined })).toBe(true); // undefined counts as started (rules.play)
    expect(marketCanTick({ started: false })).toBe(false); // Offline, before Play
    expect(marketCanTick({ started: true, over: { reason: "flipped", at: NOW } })).toBe(false);
  });
});

describe("applyMarketChange", () => {
  test("the same change on the stored deal: removed ones out, added ones at the end", () => {
    const stored = [property(1, { owned_by: "me" }), property(2), property(3)];
    const added = [property(9)];
    expect(applyMarketChange(stored, { added, removed: [2] }).map((p) => p.id)).toEqual([1, 3, 9]);
  });
});
