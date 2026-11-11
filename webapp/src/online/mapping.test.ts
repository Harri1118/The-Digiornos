import { describe, expect, test } from "bun:test";
import { PLAYER_STATUS, ROLE } from "@/entities/player/player";
import { HEALTH } from "@/entities/property/property";
import type { Game, Parcel, ServerPlayer, ServerProperty, ServerStanding } from "./api";
import { addNews, missingParcels, toClock, toGameOver, toNewsItem, toPlayer, toProperty, toStandings } from "./mapping";

const serverPlayer = (extra: Partial<ServerPlayer> = {}): ServerPlayer => ({
  id: "p1", game_id: "g1", account_id: "a1", name: "carmela", avatar: "fish", character: null, role: "made_man",
  status: "active", balance: 100_000, foreclosures: 0, trade_cooldown_until: null, crew_id: null, joined_at: "2026-11-11T10:00:00Z",
  ...extra,
});
const serverProperty = (extra: Partial<ServerProperty> = {}): ServerProperty => ({
  game_id: "g1", bbl: 4002150015, owner_player_id: "p1", worth: 11_800, health: "intact", listed_at: null,
  vested: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...extra,
});
const parcel = (bbl: number): Parcel => ({
  BBL: bbl, Address: "41-29 38 STREET", Borough: "QN", ZipCode: 11101, Latitude: 40.75, Longitude: -73.92,
  AssessTot: 70_800, AssessLand: 21_000, Shape_Area: 2500, curmkttot: 1_180_000, curtaxclass: "1",
});

describe("toPlayer", () => {
  test("a human: enums mapped, the registered icon kept", () => {
    expect(toPlayer(serverPlayer({ role: "capo", status: "jailed", foreclosures: 5 }))).toEqual({
      id: "p1", name: "carmela", balance: 100_000, role: ROLE.CAPO, status: PLAYER_STATUS.JAILED, foreclosures: 5,
      icon: "fish", character: undefined, isAgent: false,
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

  test("an agent: no icon, its character's picture", () => {
    const p = toPlayer(serverPlayer({ name: "Anthony Soprano", avatar: "players/tony-soprano.jpg", character: "tony-soprano" }));
    expect(p).toMatchObject({ name: "Anthony Soprano", icon: undefined, character: "tony-soprano", role: ROLE.MADE });
  });
});

describe("toProperty", () => {
  test("with its parcel: address and details", () => {
    const p = toProperty(serverProperty({ health: "burnt", burns: 2, vested: 5000, apy: 0.05 }), parcel(4002150015));
    expect(p).toMatchObject({
      id: 4002150015, address: "41-29 38 STREET", owned_by: "p1", worth: 11_800, status_health: HEALTH.DISREPAIR,
      burns: 2, vested: 5000, apy: 0.05, foreclosed: false, on_auction: false,
      details: { Borough: "QN", ZipCode: 11101, curtaxclass: "1", AssessTot: 70_800, AssessLand: 21_000, Shape_Area: 2500 },
    });
    expect(p.rawObj).toBeUndefined();
  });

  test("before its parcel arrives: the BBL stands in", () => {
    const p = toProperty(serverProperty({ owner_player_id: null, health: "enhanced" }), undefined);
    expect(p).toMatchObject({ address: "BBL 4002150015", owned_by: null, status_health: HEALTH.ENHANCED });
    expect(p.details.Borough).toBeNull();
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
