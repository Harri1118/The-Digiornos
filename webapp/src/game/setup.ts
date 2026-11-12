import { defaultPlayer, loadOtherPlayers, type Player } from "@/entities/player/player";
import type { Property } from "@/entities/property/property";
import { SAMPLE_NEWS } from "@/data/sampleNews";
import { PROFILE_ICONS } from "@/data/profileIcons";
import type { GameState } from "./rules";
import { byName } from "@/lib/names";
import { getRoster } from "@/data/roster";

// What the menu configures, and the local game built from it. The game is stateless (nothing is
// saved between games), so these live in localStorage: a reload of /game rebuilds the same setup.

// The human's own settings (Settings on the menu). Until accounts exist, "Antonio Alto" is a placeholder.
export type UserSettings = { name: string; iconId: string };
// "New game → Dev" on the menu: which bot characters play and everyone's starting cash. Same shape as
// the backend's POST /games: a game on this screen is always a dev game (`dev: true`, no time limit,
// `durationMinutes: null`); timed games (GAME_LENGTHS) are online games, on the server.
export type GameSetup = { botIds: string[]; startingBalance: number; durationMinutes: number | null; dev: boolean };
// When the current game started and when it ends (ms since epoch; null = never, a dev game). Stored as
// times, not a duration, so a reload of /game keeps counting down instead of starting over.
// startedAt null: a dev game that hasn't started yet (Offline until Play).
export type GameClock = { startedAt: number | null; endsAt: number | null };

export const MAX_NAME = 24;
export const STARTING_BALANCES = [50_000, 100_000, 250_000] as const;
// Online game lengths: 10 minutes for now; longer games later.
export const GAME_LENGTHS = [10, 15, 20, 30] as const;

// The bundled bot characters (ids match playerAvatars.ts), in roster order (dev ids). A game can include
// any bot of the live roster (`getRoster()`, data/roster.ts: the server's characters when it's reachable).
export const BOTS: Player[] = loadOtherPlayers();
// The same, alphabetically: how they're listed (menu face strip, Dev picker).
export const BOTS_BY_NAME: Player[] = byName(BOTS);

export const DEFAULT_SETTINGS: UserSettings = { name: defaultPlayer().name, iconId: PROFILE_ICONS[0]!.id };
export const DEFAULT_SETUP: GameSetup = { botIds: BOTS.map((b) => b.id), startingBalance: 100_000, durationMinutes: null, dev: true };

// Why a display name can't be used, or null when it's fine (checked after trimming).
export function nameError(name: string): string | null {
    const trimmed = name.trim();
    if (!trimmed) return "Enter a name.";
    if (trimmed.length > MAX_NAME) return `Keep it to ${MAX_NAME} characters.`;
    // Chats, the scoreboard and commands show players by name: yours can't be a character's.
    if ([...BOTS, ...getRoster()].some((b) => b.name.toLowerCase() === trimmed.toLowerCase())) return `${trimmed} is one of the bot characters: pick another name.`;
    return null;
}

// Stored values come from an older version or a hand edit: keep what's valid, default the rest.
export function cleanSettings(raw: unknown): UserSettings {
    const r = (raw ?? {}) as Partial<UserSettings>;
    return {
        name: typeof r.name === "string" && !nameError(r.name) ? r.name.trim() : DEFAULT_SETTINGS.name,
        iconId: PROFILE_ICONS.some((i) => i.id === r.iconId) ? r.iconId! : DEFAULT_SETTINGS.iconId,
    };
}

export function cleanSetup(raw: unknown): GameSetup {
    const r = (raw ?? {}) as Partial<GameSetup>;
    const ids = Array.isArray(r.botIds) ? getRoster().map((b) => b.id).filter((id) => r.botIds!.includes(id)) : [];
    return {
        // A game needs at least one opponent.
        botIds: ids.length ? ids : DEFAULT_SETUP.botIds,
        startingBalance: STARTING_BALANCES.some((b) => b === r.startingBalance) ? r.startingBalance! : DEFAULT_SETUP.startingBalance,
        // Always a dev game here (setups stored before timed local games were dropped included).
        durationMinutes: null,
        dev: true,
    };
}

// When this screen's game started. Local games are dev games: no end time (online games get theirs
// from the server's ends_at).
export const newClock = (startedAt: number | null): GameClock => ({ startedAt, endsAt: null });

// A stored clock (started, or not started yet), or null when there's none / it's unreadable.
export function cleanClock(raw: unknown): GameClock | null {
    const r = (raw ?? {}) as Partial<GameClock>;
    if (r.startedAt === null) return newClock(null);
    return Number.isFinite(r.startedAt) ? newClock(r.startedAt!) : null;
}

// The local game for these settings: me + the chosen bots, everyone with the starting balance, and
// sample news about bots who aren't playing left out. Its properties come from the backend
// (GameProvider: fetched and dealt by game/devDeal.ts, stored with the game): none until then.
export function newGameState(settings: UserSettings, setup: GameSetup, properties: Property[] = []): GameState {
    const me: Player = { ...defaultPlayer(), name: settings.name, icon: settings.iconId, balance: setup.startingBalance };
    const bots = getRoster()
        .filter((b) => setup.botIds.includes(b.id))
        .map(({ avatar: _, ...b }) => ({ ...b, balance: setup.startingBalance }));
    const absent = BOTS.filter((b) => !setup.botIds.includes(b.id)).map((b) => b.name);
    return {
        meId: me.id,
        players: [me, ...bots],
        properties,
        news: SAMPLE_NEWS.filter((n) => !absent.some((name) => n.text.includes(name))),
        // Everyone starts as an opponent: no crews yet.
        crews: [],
        crewInvites: [],
    };
}

// ---- localStorage ----

const SETTINGS_KEY = "digiornos.settings";
const SETUP_KEY = "digiornos.gameSetup";
const CLOCK_KEY = "digiornos.gameClock";
const DEV_PROPERTIES_KEY = "digiornos.devProperties";

function read(key: string): unknown {
    try {
        return JSON.parse(localStorage.getItem(key) ?? "null");
    } catch {
        return null; // unreadable (or storage blocked): use the defaults
    }
}
function write(key: string, value: unknown) {
    try {
        localStorage.setItem(key, JSON.stringify(value));
    } catch {
        // Storage full or blocked (private mode): the choice still applies until the page reloads.
    }
}

export const loadSettings = () => cleanSettings(read(SETTINGS_KEY));
export const saveSettings = (s: UserSettings) => write(SETTINGS_KEY, s);
export const loadSetup = () => cleanSetup(read(SETUP_KEY));
export const saveSetup = (s: GameSetup) => write(SETUP_KEY, s);

// Start game on the menu: a new game, not started yet (Offline until Play on /game), with a new set
// of properties (fetched when /game opens).
export function resetClock() {
    write(CLOCK_KEY, newClock(null));
    try {
        localStorage.removeItem(DEV_PROPERTIES_KEY);
    } catch {
        // storage blocked: nothing was stored
    }
}
// The dev game's dealt properties (raw: game/devDeal.ts `cleanDevProperties` checks them), so a
// reload of /game keeps the same ones.
export const loadDevProperties = (): unknown => read(DEV_PROPERTIES_KEY);
export const saveDevProperties = (properties: Property[]) => write(DEV_PROPERTIES_KEY, properties);
// Play on /game: the game starts now.
export function startClockNow(): GameClock {
    const clock = newClock(Date.now());
    write(CLOCK_KEY, clock);
    return clock;
}
// /game: the stored clock, so a reload keeps the game started (counting on) or Offline; opening
// /game with none stored gives a not-started game.
export function loadClock(): GameClock {
    const stored = cleanClock(read(CLOCK_KEY));
    if (stored) return stored;
    const clock = newClock(null);
    write(CLOCK_KEY, clock);
    return clock;
}
