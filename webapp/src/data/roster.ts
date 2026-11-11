import { useEffect, useSyncExternalStore } from "react";
import { BOT_CHARACTERS, PLAYER_STATUS, ROLE, type Player } from "@/entities/player/player";
import { api, type ServerProfile } from "@/online/api";

// The bot characters (menu face strip, Dev bot picker, dev games): the server's roster (GET /profiles,
// so characters added on /admin show up and retired ones don't) when the backend is reachable, else
// the bundled BOT_CHARACTERS. Bundled characters keep their dev ids (player-1…, by roster order);
// characters only the server has get `bot-<profile id>`. The order is the roster's: list with byName.

export type RosterBot = Player & {
    character: string;     // the profile id (pictures, the server's character)
    avatar: string | null; // the server's `avatar` (an uploaded picture's path), null when bundled-only
};

const bot = (id: string, name: string, character: string, avatar: string | null): RosterBot => ({
    id,
    name,
    balance: 100000,
    role: ROLE.MADE,
    status: PLAYER_STATUS.ACTIVE,
    foreclosures: 0,
    character,
    avatar,
});

export const BUNDLED_ROSTER: RosterBot[] = BOT_CHARACTERS.map(({ name, profileId }, i) => bot(`player-${i + 1}`, name, profileId, null));

// Server profiles → the roster: bundled ones first, in roster order with their dev ids (and the server's
// name and picture), then the server's other characters. null (server unreachable) → the bundled roster.
export function mergeRoster(server: ServerProfile[] | null): RosterBot[] {
    if (!server) return BUNDLED_ROSTER;
    const byId = new Map(server.map((p) => [p.id, p]));
    const bundled = BUNDLED_ROSTER.flatMap((b) => {
        const p = byId.get(b.character);
        return p ? [{ ...b, name: p.display_name, avatar: p.avatar }] : []; // retired on the server: gone
    });
    const known = new Set(BOT_CHARACTERS.map((c) => c.profileId));
    const added = server.filter((p) => !known.has(p.id)).map((p) => bot(`bot-${p.id}`, p.display_name, p.id, p.avatar));
    return [...bundled, ...added];
}

// ---- the store ----

// The last server roster is kept, so a reload of /game builds the same dev game before the fetch is back.
const KEY = "digiornos.roster";
const listeners = new Set<() => void>();
let current: RosterBot[] = mergeRoster(readCache());
let loading: Promise<void> | null = null;

function readCache(): ServerProfile[] | null {
    try {
        const cached = JSON.parse(localStorage.getItem(KEY) ?? "null");
        return Array.isArray(cached) ? cached : null;
    } catch {
        return null;
    }
}

function set(server: ServerProfile[] | null) {
    current = mergeRoster(server);
    try {
        if (server) localStorage.setItem(KEY, JSON.stringify(server));
        else localStorage.removeItem(KEY);
    } catch {
        // storage blocked: the roster still applies until the page reloads
    }
    listeners.forEach((l) => l());
}

// Fetches the roster (once per page load unless `again`); offline → the bundled one.
export function loadRoster(again = false): Promise<void> {
    if (!loading || again) loading = api.profiles().then((r) => set(r.ok ? r.data : null));
    return loading;
}

export const getRoster = () => current;

const subscribe = (l: () => void) => {
    listeners.add(l);
    return () => listeners.delete(l);
};

// The roster, re-rendering when it arrives from the server.
export function useRoster(): RosterBot[] {
    useEffect(() => void loadRoster(), []);
    return useSyncExternalStore(subscribe, getRoster);
}
