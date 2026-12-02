import { describe, expect, test } from "bun:test";
import { PLAYER_STATUS, ROLE } from "@/entities/player/player";
import { HEALTH } from "@/entities/property/property";
import type { Game, Parcel, ServerPlayer, ServerProperty, ServerStanding } from "./api";
import { routeEvent, type EventHandlers, type LiveFrame } from "./live";
import { addEventParcels, addNews, missingParcels, toClock, toGameOver, toNewsItem, toPlayer, toProperty, toStandings } from "./mapping";

const serverPlayer = (extra: Partial<ServerPlayer> = {}): ServerPlayer => ({
  id: "p1", game_id: "g1", account_id: "a1", name: "carmela", avatar: "fish", character: null, role: "made_man",
  status: "active", balance: 100_000, foreclosures: 0, trade_cooldown_until: null, crew_id: null, joined_at: "2026-11-11T10:00:00Z",
  ...extra,
});
const serverProperty = (extra: Partial<ServerProperty> = {}): ServerProperty => ({
  game_id: "g1", bbl: 4002150015, owner_player_id: "p1", worth: 11_800, health: "intact", listed_at: null,
  vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false,
  acquired_at: null, burnable_at: null, insurance_claimed: false, ...extra,
});
// A whole parcel, as the parcel API sends it (and the backend passes on).
const parcel = (bbl: number): Parcel => ({
  BBL: bbl, BoroCode: 4, Borough: "QN", Address: "41-29 38 STREET", ZipCode: 11101,
  AssessTot: 70_800, AssessLand: 21_000, ExemptTot: 0, curmkttot: 1_180_000, curtaxclass: "1",
  Latitude: 40.75, Longitude: -73.92, XCoord: 1003456, YCoord: 213456, Shape_Area: 2500,
  LandUse: "01", BldgClass: "A1", NumFloors: 2, UnitsRes: 1, YearBuilt: 1931, PropertyType: "One & two family homes", PropertyTypeSource: "landuse",
  shape_type: 5, bbox_xmin: 1003440, bbox_ymin: 213440, bbox_xmax: 1003470, bbox_ymax: 213470,
  num_parts: 1, num_points: 5, parts: [0],
  points: [[1003440, 213440], [1003470, 213440], [1003470, 213470], [1003440, 213470], [1003440, 213440]],
});

describe("toPlayer", () => {
  test("a human: enums mapped, the registered icon kept", () => {
    expect(toPlayer(serverPlayer({ role: "capo", status: "jailed", foreclosures: 5 }))).toEqual({
      id: "p1", name: "carmela", balance: 100_000, role: ROLE.CAPO, status: PLAYER_STATUS.JAILED, foreclosures: 5,
      icon: "fish", character: undefined, isAgent: false, isBot: false,
    });
  });

  test("an unknown icon id is dropped (initials instead)", () => {
    expect(toPlayer(serverPlayer({ avatar: "unicorn" })).icon).toBeUndefined();
  });

  test("kind: agents are marked (AI badge), humans and old snapshots aren't", () => {
    expect(toPlayer(serverPlayer({ kind: "agent", character: "tony-soprano" })).isAgent).toBe(true);
    expect(toPlayer(serverPlayer({ kind: "human" })).isAgent).toBe(false);
    expect(toPlayer(serverPlayer()).isAgent).toBe(false);
  });

  test("kind: bots are marked (Bot badge) and keep their profile icon", () => {
    const bot = toPlayer(serverPlayer({ kind: "bot", name: "Joey Meatballs", avatar: "pizza" }));
    expect(bot).toMatchObject({ isBot: true, isAgent: false, icon: "pizza", character: undefined });
    expect(toPlayer(serverPlayer({ kind: "agent", character: "tony-soprano" })).isBot).toBe(false);
  });

  test("an agent: no icon, its character's picture", () => {
    const p = toPlayer(serverPlayer({ name: "Anthony Soprano", avatar: "players/tony-soprano.jpg", character: "tony-soprano" }));
    expect(p).toMatchObject({ name: "Anthony Soprano", icon: undefined, character: "tony-soprano", role: ROLE.MADE });
  });
});

describe("toProperty", () => {
  test("with its parcel: the game state, and every parcel field as sent", () => {
    const sent = parcel(4002150015);
    const p = toProperty(serverProperty({ health: "burnt", burns: 2, vested: 5000, uninsured: 6250, apy: 0.05, listed_at: "2026-11-11T10:05:00Z", burnable_at: "2026-11-11T10:09:00Z", insurance_claimed: true }), sent);
    expect(p).toEqual({
      id: 4002150015, game_id: "g1", address: "41-29 38 STREET", owned_by: "p1", worth: 11_800, status_health: HEALTH.DISREPAIR,
      details: sent, listed_at: "2026-11-11T10:05:00Z",
      burns: 2, vested: 5000, uninsured: 6250, apy: 0.05, foreclosed: false, on_auction: false,
      burnable_at: "2026-11-11T10:09:00Z", insurance_claimed: true,
    });
    // Nothing dropped, the outline included, and any field the parcel API adds later.
    const extra = { ...sent, PropertyType: "Multi-family walk-up", PropertyTypeSource: "bldgclass", YearBuilt: 1931, NewField: 7 } as Parcel;
    expect(toProperty(serverProperty(), extra).details).toEqual(extra);
    expect(Object.keys(p.details!).sort()).toEqual(Object.keys(sent).sort());
  });

  test("before its parcel arrives: the BBL stands in, no details", () => {
    const p = toProperty(serverProperty({ owner_player_id: null, health: "enhanced" }), undefined);
    expect(p).toMatchObject({ address: "BBL 4002150015", owned_by: null, status_health: HEALTH.ENHANCED, details: null, listed_at: null });
  });
});

describe("toClock", () => {
  const game = { created_at: "2026-11-11T10:00:00Z", started_at: "2026-11-11T10:01:00Z", ends_at: "2026-11-11T10:11:00Z" } as Game;
  test("started_at and ends_at", () => {
    expect(toClock(game)).toEqual({ startedAt: Date.parse("2026-11-11T10:01:00Z"), endsAt: Date.parse("2026-11-11T10:11:00Z") });
  });
  test("no ends_at (no limit, or not sent): no end", () => {
    expect(toClock({ ...game, ends_at: null }).endsAt).toBeNull();
    expect(toClock({ ...game, ends_at: undefined }).endsAt).toBeNull();
  });
});

describe("parcels from live events", () => {
  // A market refresh, as the WebSocket (and wait_for_events) sends it.
  const refresh = (parcels: unknown[]): LiveFrame => ({
    id: 90, type: "property", created_at: "2026-11-11T10:10:00Z",
    payload: { market: { added: parcels.map((p) => (p as Parcel).BBL), removed: [7] }, parcels },
  });

  test("a market refresh's parcels are cached at once: the refetched snapshot needs no request", () => {
    const cache = new Map<number, Parcel>([[1, parcel(1)]]);
    const frame = refresh([parcel(2), parcel(3)]);
    // As the online provider handles it: cache the parcels, then refetch the snapshot.
    const handlers: EventHandlers = { property: (payload) => (addEventParcels(payload, cache), "refetch") };
    expect(routeEvent(frame, handlers)).toBe("refetch");
    expect([...cache.keys()].sort()).toEqual([1, 2, 3]);
    const snapshot = [1, 2, 3].map((bbl) => serverProperty({ bbl, owner_player_id: bbl === 1 ? "p1" : null }));
    expect(missingParcels(snapshot, cache)).toEqual([]); // nothing for POST /parcels
    const shown = snapshot.map((p) => toProperty(p, cache.get(p.bbl)));
    expect(shown.map((p) => p.address)).toEqual(["41-29 38 STREET", "41-29 38 STREET", "41-29 38 STREET"]);
    expect(shown[2]!.details).toEqual(parcel(3));
  });

  test("a join's starting parcel too; a cached parcel isn't replaced; junk is ignored", () => {
    const cache = new Map<number, Parcel>([[1, parcel(1)]]);
    expect(addEventParcels({ player_id: "p2", joined: true, bbl: 5, parcels: [parcel(5)] }, cache)).toBe(true);
    expect(cache.get(5)).toEqual(parcel(5));
    expect(addEventParcels({ parcels: [{ ...parcel(1), Address: "CHANGED" }] }, cache)).toBe(false);
    expect(cache.get(1)!.Address).toBe("41-29 38 STREET");
    expect(addEventParcels({ bbl: 1, owner_player_id: "p1" }, cache)).toBe(false); // an action's property event
    expect(addEventParcels({ parcels: [null, { Address: "no BBL" }] }, cache)).toBe(false);
  });

  test("a parcel sent without its large outline is shown at once, and fetched whole", () => {
    const { points: _p, parts: _q, ...noOutline } = parcel(8);
    const cache = new Map<number, Parcel>();
    addEventParcels(refresh([noOutline]).payload, cache);
    expect(toProperty(serverProperty({ bbl: 8 }), cache.get(8)).address).toBe("41-29 38 STREET");
    expect(missingParcels([serverProperty({ bbl: 8 })], cache)).toEqual([[8]]);
  });
});

test("missingParcels: only uncached BBLs, deduplicated, in batches", () => {
  const props = [1, 2, 2, 3, 4, 5].map((bbl) => serverProperty({ bbl }));
  expect(missingParcels(props, new Map([[3, parcel(3)]]), 2)).toEqual([[1, 2], [4, 5]]);
  expect(missingParcels(props, new Map([1, 2, 3, 4, 5].map((b) => [b, parcel(b)])))).toEqual([]);
});

describe("toGameOver", () => {
  const game = (extra: Partial<Game>) => ({ status: "in_progress", ended_at: null, ended_by: null, ...extra }) as Game;
  const me = serverPlayer();

  test("running, I'm in: not over", () => {
    expect(toGameOver(game({}), me, 5)).toBeUndefined();
    expect(toGameOver(game({ status: "active" }), me, 5)).toBeUndefined();
    expect(toGameOver(game({ status: "lobby" }), me, 5)).toBeUndefined();
  });

  test("I flipped / went broke: over for me while the others play on", () => {
    expect(toGameOver(game({}), { ...me, out_reason: "flipped" }, 5)).toEqual({ reason: "flipped", at: 5 });
    expect(toGameOver(game({}), { ...me, out_reason: "debt" }, 5)).toEqual({ reason: "debt", at: 5 });
  });

  test("ended by the server: time limit or last one standing", () => {
    const at = "2026-11-11T10:11:00Z";
    expect(toGameOver(game({ status: "ended", ended_at: at, ended_by: "time_limit" }), me, 5)).toEqual({ reason: "time", at: Date.parse(at) });
    expect(toGameOver(game({ status: "ended", ended_at: at, ended_by: "last_standing" }), me, 5)).toEqual({ reason: "last_standing", at: Date.parse(at) });
    expect(toGameOver(game({ status: "ended", ended_at: at, ended_by: "humans_out" }), me, 5)).toEqual({ reason: "humans_out", at: Date.parse(at) });
  });
});

test("toStandings: the server's places and numbers, players from the snapshot, out reasons", () => {
  const players = [toPlayer(serverPlayer({ id: "p1", name: "carmela" })), toPlayer(serverPlayer({ id: "p2", name: "adriana", avatar: "gem" }))];
  const properties = [toProperty(serverProperty({ bbl: 1, owner_player_id: "p2" }), undefined), toProperty(serverProperty({ bbl: 2, owner_player_id: "p2" }), undefined)];
  const row = (extra: Partial<ServerStanding>): ServerStanding => ({
    place: 1, player_id: "p1", name: "carmela", avatar: "fish", character: null, balance: 0, property_worth: 0, net_worth: 0, out_reason: null, ...extra,
  });
  const rows = toStandings(
    [
      row({ place: 2, player_id: "p1", balance: 90_000, net_worth: 90_000, out_reason: "flipped" }),
      row({ place: 1, player_id: "p2", name: "adriana", balance: 10_000, property_worth: 23_600, net_worth: 33_600 }),
      row({ place: 3, player_id: "gone", name: "Anthony Soprano", avatar: "players/tony-soprano.jpg", character: "tony-soprano", out_reason: "debt" }),
    ],
    players,
    properties,
  );
  expect(rows.map((r) => [r.rank, r.player.name, r.netWorth, r.properties, r.portfolio, r.out])).toEqual([
    [1, "adriana", 33_600, 2, 23_600, undefined],
    [2, "carmela", 90_000, 0, 0, "flipped"],
    [3, "Anthony Soprano", 0, 0, 0, "debt"],
  ]);
  // A player missing from the snapshot is rebuilt from the standing (an agent: their picture).
  expect(rows[2]!.player).toMatchObject({ id: "gone", character: "tony-soprano", icon: undefined });
});

describe("news events", () => {
  test("toNewsItem: the payload as a feed item; anything else is null", () => {
    expect(toNewsItem({ id: 77, kind: "sale", text: "Tony bought 12 ELM ST." }, "2026-11-11T09:01:02.123Z")).toEqual({
      id: 77, kind: "sale", text: "Tony bought 12 ELM ST.", at: Date.parse("2026-11-11T09:01:02.123Z"),
    });
    expect(toNewsItem({ id: 78, kind: "market", text: "5 new listings." }, "")?.kind).toBe("market");
    expect(toNewsItem({ kind: "sale" }, "")).toBeNull();
    expect(toNewsItem(null, "")).toBeNull();
  });

  test("addNews: oldest first, each item once (replays and repeats are harmless)", () => {
    const n = (id: number) => ({ id, kind: "sale" as const, text: `#${id}`, at: id });
    const feed = addNews([], [n(2), n(1)]);
    expect(feed.map((x) => x.id)).toEqual([1, 2]);
    expect(addNews(feed, [n(2), n(1)])).toBe(feed); // nothing new: the same array
    expect(addNews(feed, [n(3), n(3)]).map((x) => x.id)).toEqual([1, 2, 3]);
  });
});
