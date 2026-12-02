import { PLAYER_STATUS, ROLE, type Player } from "@/entities/player/player";
import { HEALTH, type Property } from "@/entities/property/property";
import { profileIcon } from "@/data/profileIcons";
import type { GameClock } from "@/game/setup";
import type { Crew, GameOver, Standing } from "@/game/rules";
import type { NewsItem, NewsKind } from "@/data/sampleNews";
import { isRunning, type Game, type Parcel, type ServerCrew, type ServerNewsItem, type ServerPlayer, type ServerProperty, type ServerStanding } from "./api";

// The server's shapes → the game's own types, so the same panels draw online and dev games.
// Pure (tested in mapping.test.ts).

const ROLES: Record<ServerPlayer["role"], ROLE> = { capo: ROLE.CAPO, consigliere: ROLE.CONSIGLIERE, made_man: ROLE.MADE };
const STATUSES: Record<ServerPlayer["status"], PLAYER_STATUS> = {
  active: PLAYER_STATUS.ACTIVE,
  disconnected: PLAYER_STATUS.DISCONNECTED,
  won: PLAYER_STATUS.WON,
  defeated: PLAYER_STATUS.DEFEATED,
  jailed: PLAYER_STATUS.JAILED,
};
const HEALTHS: Record<ServerProperty["health"], HEALTH> = { intact: HEALTH.INTACT, enhanced: HEALTH.ENHANCED, burnt: HEALTH.DISREPAIR };

export function toPlayer(p: ServerPlayer): Player {
  return {
    id: p.id,
    name: p.name,
    balance: p.balance,
    role: ROLES[p.role] ?? ROLE.MADE,
    // Presence: an active player whose live connection dropped shows as Disconnected (not out).
    status: p.online === false && p.status === "active" ? PLAYER_STATUS.DISCONNECTED : (STATUSES[p.status] ?? PLAYER_STATUS.ACTIVE),
    foreclosures: p.foreclosures,
    // Humans and bots: their profile icon (if it's one we know). Agents: their character's picture.
    icon: !p.character && profileIcon(p.avatar ?? undefined) ? p.avatar! : undefined,
    character: p.character ?? undefined,
    isAgent: p.kind === "agent",
    isBot: p.kind === "bot",
    out: p.out_reason ?? undefined,
  };
}

export const toCrew = (c: ServerCrew): Crew => ({ id: c.id, name: c.name, capoId: c.capo_player_id, memberIds: c.member_ids });

// The server's news items (snapshot / "View all") as feed items.
export const toNews = (n: ServerNewsItem): NewsItem => ({ id: n.id, kind: n.kind as NewsKind, text: n.text, at: Date.parse(n.at) });

// `parcel` (the parcel API's data, via the backend) has the address and details; until it arrives the BBL stands in.
export function toProperty(p: ServerProperty, parcel: Parcel | undefined): Property {
  return {
    id: p.bbl,
    game_id: p.game_id,
    address: parcel?.Address ?? `BBL ${p.bbl}`,
    owned_by: p.owner_player_id,
    worth: p.worth,
    status_health: HEALTHS[p.health] ?? HEALTH.INTACT,
    details: parcel ?? null, // the whole parcel, as the backend sent it
    listed_at: p.listed_at,
    vested: p.vested,
    uninsured: p.uninsured,
    apy: p.apy,
    burns: p.burns,
    foreclosed: p.foreclosed,
    on_auction: p.on_auction,
    burnable_at: p.burnable_at,
    insurance_claimed: p.insurance_claimed,
  };
}

// The game's clock from the server: started_at, and ends_at (null = no time limit, a dev game).
export function toClock(game: Game): GameClock {
  return {
    startedAt: Date.parse(game.started_at ?? game.created_at),
    endsAt: game.ends_at ? Date.parse(game.ends_at) : null,
  };
}

// BBLs in the snapshot whose parcel details aren't cached yet, in batches the backend accepts
// (POST /games/:id/parcels, at most 1000).
// A parcel from a live event without its outline (`points` absent: it was large) counts as missing.
export function missingParcels(properties: ServerProperty[], cached: ReadonlyMap<number, Parcel>, batch = 1000): number[][] {
  const whole = (p: Parcel | undefined) => p !== undefined && "points" in p;
  const missing = [...new Set(properties.map((p) => p.bbl))].filter((bbl) => !whole(cached.get(bbl)));
  const batches: number[][] = [];
  for (let i = 0; i < missing.length; i += batch) batches.push(missing.slice(i, i + batch));
  return batches;
}

// The parcels a live event carries (a join's starting property, a market refresh's new listings:
// `payload.parcels`, whole unless the outline was large) go straight into the cache, so the snapshot
// refetch that follows has every address without asking. A parcel already cached is kept (it may be
// the whole one). True if any were new.
export function addEventParcels(payload: unknown, cache: Map<number, Parcel>): boolean {
  const parcels = (payload as { parcels?: unknown } | null)?.parcels;
  if (!Array.isArray(parcels)) return false;
  let added = false;
  for (const p of parcels as Parcel[]) {
    if (typeof p?.BBL !== "number" || cache.has(p.BBL)) continue;
    cache.set(p.BBL, p);
    added = true;
  }
  return added;
}

// Whether (and why) the game is over for me: I'm out (flipped / debt) even while the others play
// on, or the server ended the game (time limit / last one standing / every human out).
export function toGameOver(game: Game, me: ServerPlayer | undefined, now: number): GameOver | undefined {
  const at = game.ended_at ? Date.parse(game.ended_at) : now;
  if (me?.out_reason) return { reason: me.out_reason, at };
  if (isRunning(game.status) || game.status === "lobby") return undefined;
  const reason = game.ended_by === "last_standing" || game.ended_by === "humans_out" ? game.ended_by : "time";
  return { reason, at };
}

// The server's final standings (its order and places) for the scoreboard. `players` / `properties`
// are the mapped snapshot: a standing's player row and property count come from there.
export function toStandings(rows: ServerStanding[], players: Player[], properties: Property[]): Standing[] {
  return [...rows]
    .sort((a, b) => a.place - b.place)
    .map((r) => ({
      player: players.find((p) => p.id === r.player_id) ?? {
        id: r.player_id,
        name: r.name,
        balance: r.balance,
        role: ROLE.MADE,
        status: PLAYER_STATUS.ACTIVE,
        foreclosures: 0,
        icon: !r.character && profileIcon(r.avatar ?? undefined) ? r.avatar! : undefined,
        character: r.character ?? undefined,
        isAgent: r.kind === "agent",
        isBot: r.kind === "bot",
      },
      properties: properties.filter((p) => p.owned_by === r.player_id).length,
      portfolio: r.property_worth,
      netWorth: r.net_worth,
      rank: r.place,
      out: r.out_reason ?? undefined,
    }));
}

// A `news` event's payload ({ id, kind, text }) as a feed item, or null if it isn't one.
export function toNewsItem(payload: unknown, createdAt: string): NewsItem | null {
  const p = payload as { id?: unknown; kind?: unknown; text?: unknown } | null;
  if (!p || typeof p.id !== "number" || typeof p.text !== "string") return null;
  const at = Date.parse(createdAt);
  return { id: p.id, kind: (typeof p.kind === "string" ? p.kind : "sale") as NewsKind, text: p.text, at: Number.isNaN(at) ? Date.now() : at };
}

// Adds news items to a feed (oldest first), once each: an item seen twice (replayed, or already in
// the snapshot) is kept once.
export function addNews(feed: NewsItem[], items: NewsItem[]): NewsItem[] {
  const ids = new Set(feed.map((n) => n.id));
  const fresh = items.filter((n) => !ids.has(n.id) && (ids.add(n.id), true));
  return fresh.length ? [...feed, ...fresh].sort((a, b) => a.id - b.id) : feed;
}
