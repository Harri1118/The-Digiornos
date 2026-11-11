import { defaultPlayer, loadOtherPlayers, type Player } from "@/entities/player/player";
import { loadProperties } from "@/entities/property/property";
import { SAMPLE_NEWS } from "@/data/sampleNews";
import { PROFILE_ICONS } from "@/data/profileIcons";
import type { GameState } from "./rules";

// What the menu configures, and the local game built from it. The game is stateless (nothing is
// saved between games), so these live in localStorage: a reload of /game rebuilds the same setup.

// The human's own settings (Settings on the menu). Until accounts exist, "Antonio Alto" is a placeholder.
export type UserSettings = { name: string; iconId: string };
// "New game" on the menu: which bot characters play, everyone's starting cash, and how long the game lasts.
// Same shape as the backend's POST /games: `dev: true` is a test game with no time limit
// (`durationMinutes: null`); otherwise `durationMinutes` is one of GAME_LENGTHS.
export type GameSetup = { botIds: string[]; startingBalance: number; durationMinutes: number | null; dev: boolean };
// When the current game started and when it ends (ms since epoch; null = never, a dev game). Stored as
// times, not a duration, so a reload of /game keeps counting down instead of starting over.
export type GameClock = { startedAt: number; endsAt: number | null };

export const MAX_NAME = 24;
export const STARTING_BALANCES = [50_000, 100_000, 250_000] as const;
// 10 minutes for now; longer games later.
export const GAME_LENGTHS = [10, 15, 20, 30] as const;

// The bot characters a game can include (ids match playerAvatars.ts).
export const BOTS: Player[] = loadOtherPlayers();

export const DEFAULT_SETTINGS: UserSettings = { name: defaultPlayer().name, iconId: PROFILE_ICONS[0]!.id };
export const DEFAULT_SETUP: GameSetup = { botIds: BOTS.map((b) => b.id), startingBalance: 100_000, durationMinutes: 10, dev: false };

// Why a display name can't be used, or null when it's fine (checked after trimming).
export function nameError(name: string): string | null {
    const trimmed = name.trim();
    if (!trimmed) return "Enter a name.";
    if (trimmed.length > MAX_NAME) return `Keep it to ${MAX_NAME} characters.`;
    // Chats, the scoreboard and commands show players by name: yours can't be a character's.
    if (BOTS.some((b) => b.name.toLowerCase() === trimmed.toLowerCase())) return `${trimmed} is one of the bot characters: pick another name.`;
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
    const ids = Array.isArray(r.botIds) ? BOTS.map((b) => b.id).filter((id) => r.botIds!.includes(id)) : [];
    return {
        // A game needs at least one opponent.
        botIds: ids.length ? ids : DEFAULT_SETUP.botIds,
        startingBalance: STARTING_BALANCES.some((b) => b === r.startingBalance) ? r.startingBalance! : DEFAULT_SETUP.startingBalance,
        // dev and durationMinutes always agree: a dev game has no length.
        durationMinutes: r.dev === true ? null : GAME_LENGTHS.some((m) => m === r.durationMinutes) ? r.durationMinutes! : DEFAULT_SETUP.durationMinutes,
        dev: r.dev === true,
    };
}

export const newClock = (setup: GameSetup, now: number): GameClock => ({
    startedAt: now,
    endsAt: setup.dev || setup.durationMinutes === null ? null : now + setup.durationMinutes * 60_000,
});

// A stored clock that fits this setup, or null (then a new one starts). A dev game never ends,
// whatever end time is stored.
export function cleanClock(raw: unknown, setup: GameSetup): GameClock | null {
    const r = (raw ?? {}) as Partial<GameClock>;
    if (!Number.isFinite(r.startedAt)) return null;
    if (setup.dev) return { startedAt: r.startedAt!, endsAt: null };
    return Number.isFinite(r.endsAt) && r.endsAt! > r.startedAt! ? { startedAt: r.startedAt!, endsAt: r.endsAt! } : null;
}

// The local game for these settings: me + the chosen bots, everyone with the starting balance.
// Properties are assigned as before (10 to me, one to each other player), and sample news about bots
// who aren't playing is left out.
export function newGameState(settings: UserSettings, setup: GameSetup): GameState {
    const me: Player = { ...defaultPlayer(), name: settings.name, icon: settings.iconId, balance: setup.startingBalance };
    const bots = BOTS.filter((b) => setup.botIds.includes(b.id)).map((b) => ({ ...b, balance: setup.startingBalance }));
    const absent = BOTS.filter((b) => !setup.botIds.includes(b.id)).map((b) => b.name);
    return {
        meId: me.id,
        players: [me, ...bots],
        properties: loadProperties(me.id, bots.map((b) => b.id)),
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

// Start game on the menu: a new game gets a fresh clock.
export const startClock = (setup: GameSetup) => write(CLOCK_KEY, newClock(setup, Date.now()));
// /game: the running game's clock (also after a reload); opening /game with none starts one.
export function loadOrStartClock(setup: GameSetup): GameClock {
    const stored = cleanClock(read(CLOCK_KEY), setup);
    if (stored) return stored;
    const clock = newClock(setup, Date.now());
    write(CLOCK_KEY, clock);
    return clock;
}
