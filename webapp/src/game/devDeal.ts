import { DEV_GAME_ID, type Property } from "@/entities/property/property";
import { byName } from "@/lib/names";
import type { DevProperty } from "@/online/api";
import { toProperty } from "@/online/mapping";

// A dev game's properties come from the backend (GET /dev/properties: random real parcels, each
// vacant, owned or destroyed). Owned and destroyed ones are dealt: every third to me (about a third,
// starting with the first), the others round-robin across the bots in alphabetical order. Owned ones
// are dealt before destroyed ones, so I start with an intact one. Vacant ones stay on the market.
export function dealDevProperties(list: readonly DevProperty[], meId: string, bots: readonly { id: string; name: string }[]): Property[] {
  const dealt = [...list.filter((p) => p.state === "owned"), ...list.filter((p) => p.state === "destroyed")];
  const players = byName(bots);
  const owner = new Map<number, string>();
  let bot = 0;
  dealt.forEach((p, i) => owner.set(p.bbl, i % 3 === 0 || !players.length ? meId : players[bot++ % players.length]!.id));
  return list.map((p) => {
    const owned_by = owner.get(p.bbl) ?? null;
    // Dealt: a starting property (never listed). On the market: since the server's listing time.
    return { ...toProperty({ ...p, game_id: DEV_GAME_ID }, p.parcel), owned_by, listed_at: owned_by ? null : (p.listed_at ?? new Date().toISOString()) };
  });
}

// The stored deal of this dev game (a reload keeps its properties), or null when there's none or it
// doesn't fit the game (unreadable, a parcel without its point, an owner who isn't playing): then
// the game fetches a new set.
export function cleanDevProperties(raw: unknown, playerIds: readonly string[]): Property[] | null {
  if (!Array.isArray(raw) || !raw.length) return null;
  const ok = raw.every((p: Partial<Property> | null) =>
    typeof p?.id === "number" &&
    typeof p.details?.Latitude === "number" &&
    typeof p.details.Longitude === "number" &&
    (p.owned_by === null || playerIds.includes(p.owned_by!)),
  );
  return ok ? (raw as Property[]) : null;
}
