import { PLAYER_STATUS, ROLE, type Player } from "@/entities/player/player";
import { HEALTH, type Property } from "@/entities/property/property";
import { profileIcon } from "@/data/profileIcons";
import type { GameClock } from "@/game/setup";
import type { GameOver, Standing } from "@/game/rules";
import { isRunning, type Game, type Parcel, type ServerPlayer, type ServerProperty, type ServerStanding } from "./api";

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
    status: STATUSES[p.status] ?? PLAYER_STATUS.ACTIVE,
    foreclosures: p.foreclosures,
    // Humans: the profile icon they registered with (if it's one we know). Agents: their character's picture.
    icon: !p.character && profileIcon(p.avatar ?? undefined) ? p.avatar! : undefined,
    character: p.character ?? undefined,
  };
}

// `parcel` (from the parcel API) has the address and details; until it arrives the BBL stands in.
export function toProperty(p: ServerProperty, parcel: Parcel | undefined): Property {
  return {
    id: p.bbl,
    address: parcel?.Address ?? `BBL ${p.bbl}`,
    owned_by: p.owner_player_id,
    worth: p.worth,
    status_health: HEALTHS[p.health] ?? HEALTH.INTACT,
    details: {
      Borough: parcel?.Borough ?? null,
      ZipCode: parcel?.ZipCode ?? null,
      curtaxclass: parcel?.curtaxclass ?? null,
      AssessTot: parcel?.AssessTot ?? null,
      AssessLand: parcel?.AssessLand ?? null,
      Shape_Area: parcel?.Shape_Area ?? null,
    },
    vested: p.vested,
    apy: p.apy,
    burns: p.burns,
    foreclosed: p.foreclosed,
    on_auction: p.on_auction,
  };
}

// The game's clock from the server: started_at, and ends_at (null = no time limit, a dev game).
export function toClock(game: Game): GameClock {
  return {
    startedAt: Date.parse(game.started_at ?? game.created_at),
    endsAt: game.ends_at ? Date.parse(game.ends_at) : null,
  };
}

// BBLs in the snapshot whose parcel details aren't cached yet, in batches the parcel API accepts.
export function missingParcels(properties: ServerProperty[], cached: ReadonlyMap<number, Parcel>, batch = 1000): number[][] {
  const missing = [...new Set(properties.map((p) => p.bbl))].filter((bbl) => !cached.has(bbl));
  const batches: number[][] = [];
  for (let i = 0; i < missing.length; i += batch) batches.push(missing.slice(i, i + batch));
  return batches;
}

// Whether (and why) the game is over for me: I'm out (flipped / debt) even while the others play
// on, or the server ended the game (time limit / last one standing).
export function toGameOver(game: Game, me: ServerPlayer | undefined, now: number): GameOver | undefined {
  const at = game.ended_at ? Date.parse(game.ended_at) : now;
  if (me?.out_reason) return { reason: me.out_reason, at };
  if (isRunning(game.status) || game.status === "lobby") return undefined;
  return { reason: game.ended_by === "last_standing" ? "last_standing" : "time", at };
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
      },
      properties: properties.filter((p) => p.owned_by === r.player_id).length,
      portfolio: r.property_worth,
      netWorth: r.net_worth,
      rank: r.place,
      out: r.out_reason ?? undefined,
    }));
}
