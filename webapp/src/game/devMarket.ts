import { DEV_GAME_ID, type Property } from "@/entities/property/property";
import type { DevProperty } from "@/online/api";
import { toProperty } from "@/online/mapping";
import { addNews, type GameState, type Rng } from "./rules";

// Dev games only: a fast market loop, so a test run sees the market move. Online games keep the
// backend's real loop (every 10–15 min, +5–15, −4–5). Every tick takes the oldest unsold listings
// off the market and adds a few new unowned ones (GET /dev/properties?state=vacant).
export const DEV_MARKET = {
    TICK_MS: 10_000,  // a tick every 10 s while the game is in progress
    ADD_MIN: 1,       // new listings per tick: 1–3...
    ADD_MAX: 3,
    REMOVE_MIN: 1,    // ...and 1–2 unsold ones taken off, the oldest first
    REMOVE_MAX: 2,
    CAP: 30,          // never more unsold listings than this; none added while the market holds it
} as const;

// A listing: on the market, nobody's (foreclosed ones are off the market for good).
export const isListing = (p: Property) => p.owned_by === null && !p.foreclosed && !p.on_auction;

// In progress: after Play (not Offline) and not over. The loop ticks only then (and while it's on);
// "Refresh market now" too.
export const marketCanTick = (s: Pick<GameState, "started" | "over">) => s.started !== false && !s.over;

const roll = (min: number, max: number, rng: Rng) => min + Math.floor(rng() * (max - min + 1));
const listingCount = (properties: readonly Property[]) => properties.filter(isListing).length;
// Room for new listings once `removing` are off: none while the market already holds CAP.
const room = (listings: number, removing: number) => (listings >= DEV_MARKET.CAP ? 0 : DEV_MARKET.CAP - (listings - removing));

// A tick's rolls, before the fetch: how many listings come off (1–2) and how many new ones to fetch
// (1–3, never past the cap; 0 while the market already holds CAP).
export function planTick(properties: readonly Property[], rng: Rng): { fetch: number; remove: number } {
    const listings = listingCount(properties);
    const remove = Math.min(roll(DEV_MARKET.REMOVE_MIN, DEV_MARKET.REMOVE_MAX, rng), listings);
    return { fetch: Math.min(roll(DEV_MARKET.ADD_MIN, DEV_MARKET.ADD_MAX, rng), room(listings, remove)), remove };
}

export type MarketChange = { added: Property[]; removed: number[] };

// One tick, on the state as it is when the fetch returns: takes `remove` unsold listings off (the
// oldest first: one without a listing time, e.g. sold back, counts as the oldest), never anyone's
// property; then adds the fetched parcels as listings since `now`, skipping any BBL already in the
// game, never past the cap, and none if the market already held CAP. News like the real loop's.
export function marketTick(s: GameState, fetched: readonly DevProperty[], remove: number, now: number): { state: GameState; change: MarketChange } {
    const listings = s.properties.filter(isListing);
    const listedAt = (p: Property) => (p.listed_at === null ? -Infinity : Date.parse(p.listed_at));
    const removed = [...listings].sort((a, b) => listedAt(a) - listedAt(b)).slice(0, remove).map((p) => p.id);

    const inGame = new Set(s.properties.map((p) => p.id));
    const added: Property[] = [];
    for (const p of fetched) {
        if (added.length >= room(listings.length, removed.length)) break;
        if (inGame.has(p.bbl)) continue;
        inGame.add(p.bbl);
        added.push({ ...toProperty({ ...p, game_id: DEV_GAME_ID, acquired_at: null, burnable_at: null, insurance_claimed: false }, p.parcel), owned_by: null, listed_at: new Date(now).toISOString() });
    }

    const change = { added, removed };
    let state: GameState = { ...s, properties: applyMarketChange(s.properties, change) };
    if (added.length) state = addNews(state, "market", added.length === 1 ? "1 new property hit the market." : `${added.length} new properties hit the market.`);
    return { state, change };
}

// The same change on another list of properties (the stored dev deal, so a reload keeps the market).
export const applyMarketChange = (properties: readonly Property[], { added, removed }: MarketChange): Property[] => [
    ...properties.filter((p) => !removed.includes(p.id)),
    ...added,
];
