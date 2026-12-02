import { DEV_GAME_ID, type Property } from "@/entities/property/property";
import { byName } from "@/lib/names";
import type { DevProperty } from "@/online/api";
import { toProperty } from "@/online/mapping";

// A dev game's properties come from the backend (GET /dev/properties: random real parcels, each
// vacant, owned or destroyed). Like the real game, every player starts with exactly ONE property: the
// owned and destroyed parcels are the starting properties, owned (intact) ones first, so I get a
// playable one when there is one: one to me, then one to each bot in alphabetical order. With fewer of
// them than players, the last bots start with none (fine in a dev game). Leftovers go on the market
// since `now`, unowned, keeping their health (a leftover burnt one shows red). Vacant ones stay on the
// market since the server's listing time.
export function dealDevProperties(list: readonly DevProperty[], meId: string, bots: readonly { id: string; name: string }[], now = Date.now()): Property[] {
  const starts = [...list.filter((p) => p.state === "owned"), ...list.filter((p) => p.state === "destroyed")];
  const players = [meId, ...byName(bots).map((b) => b.id)];
  const owner = new Map(starts.slice(0, players.length).map((p, i) => [p.bbl, players[i]!]));
  return list.map((p) => {
    const owned_by = owner.get(p.bbl) ?? null;
    // A starting property is never listed; a leftover is listed now; a vacant one since the server says.
    const listed_at = owned_by ? null : p.state === "vacant" ? (p.listed_at ?? new Date(now).toISOString()) : new Date(now).toISOString();
    return { ...toProperty({ ...p, game_id: DEV_GAME_ID, acquired_at: null, burnable_at: null, insurance_claimed: false }, p.parcel), owned_by, listed_at };
  });
}

// The stored deal of this dev game (a reload keeps its properties), or null when there's none or it
// doesn't fit the game (unreadable, a parcel without its point, an owner who isn't playing, a player
// with more than one property: a deal from before the one-start-each rule): then the game fetches a
// new set. The stored deal never records trades, so each player still owns at most one there.
export function cleanDevProperties(raw: unknown, playerIds: readonly string[]): Property[] | null {
  if (!Array.isArray(raw) || !raw.length) return null;
  const owners = new Set<string>();
  const ok = raw.every((p: Partial<Property> | null) => {
    if (typeof p?.id !== "number" || typeof p.details?.Latitude !== "number" || typeof p.details.Longitude !== "number") return false;
    if (p.owned_by === null) return true;
    if (!playerIds.includes(p.owned_by!) || owners.has(p.owned_by!)) return false;
    owners.add(p.owned_by!);
    return true;
  });
  return ok ? (raw as Property[]) : null;
}
