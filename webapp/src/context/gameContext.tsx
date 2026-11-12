import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Property } from "@/entities/property/property";
import type { Player } from "@/entities/player/player";
import type { NewsItem } from "@/data/sampleNews";
import { loadClock, loadDevProperties, loadSettings, loadSetup, newGameState, saveDevProperties, startClockNow, type GameClock } from "@/game/setup";
import { cleanDevProperties, dealDevProperties } from "@/game/devDeal";
import { applyMarketChange, DEV_MARKET, marketCanTick, marketTick, planTick } from "@/game/devMarket";
import { api, type DevProperty } from "@/online/api";
import * as rules from "@/game/rules";
import type { Crew, GameOver, GameState, Standing } from "@/game/rules";

// What every action returns, so callers can show it: a success message or why it was refused.
export type ActionResult = { ok: true; message: string } | { ok: false; error: string };

// Two providers fill this in: GameProvider (dev: the whole game runs on this screen, rules.ts) and
// OnlineGameProvider (online/onlineGameContext.tsx: the server's snapshot, REST actions).
export type GameContextValue = {
    // "local": a dev game on this screen; "online": a game on the server.
    mode: "local" | "online";
    // Players: the current player ("me") and everyone else.
    me: Player;
    others: Player[];
    players: Player[];
    getPlayer: (id: string) => Player | undefined;

    // Property entries: the single source of truth. Components read entries from here (never keep
    // their own copies), so a change shows up everywhere.
    properties: Property[];
    getProperty: (id: number) => Property | undefined;
    // Properties owned by the player with this id (Player.id), in catalogue order.
    propertiesOf: (playerId: string) => Property[];
    // Close by the current player (placeholder until real location: the first ten on the map).
    isNearby: (id: number) => boolean;
    // Merge changes into one entry, e.g. when the backend reports a new owner, worth or health.
    updateProperty: (id: number, changes: Partial<Omit<Property, "id">>) => void;

    // Recent news, oldest first.
    news: NewsItem[];
    // "Clear" in Recent news hides every item up to this id (the full log keeps them). Online it's
    // stored on the server per player; on this screen it lasts for the game.
    newsClearedThrough: number;
    clearNews: (throughId: number) => Promise<ActionResult>;

    // When the game started and ends (endsAt null: a dev game, no time limit).
    clock: GameClock;
    // Set once the game is over (time ran out, or you flipped); every action is refused after that.
    over: GameOver | undefined;
    // Online, once the server has ended the game: its final standings (its places). Otherwise the
    // scoreboard ranks the players itself (rules.standings).
    finalStandings?: Standing[];

    // Crews (clans). Everyone starts in none.
    crews: Crew[];
    crewOf: (playerId: string) => Crew | undefined;
    // An invite from my crew to this player is waiting for their answer.
    crewInvitePending: (playerId: string) => boolean;

    // Dev games: set while the game's properties are being fetched from the backend (error null) or
    // couldn't be (error: why, with `retry`). Undefined once they're in, and in online games.
    loadingProperties?: { error: string | null; retry: () => void };

    // Dev games only (the DEV menu): the fast market loop (game/devMarket.ts), on by default. `canTick`:
    // the game is in progress (after Play, not over), when the loop runs and "Refresh market now" works.
    devMarket?: { on: boolean; setOn: (on: boolean) => void; refresh: () => void; canTick: boolean };

    // TEMPORARY (the "Properties JSON" header tab): every property object as this mode has it.
    debugProperties: unknown[];

    // Game actions by the current player (rules in game/rules.ts on this screen; the server's in
    // online games). Async wherever online makes a REST call. startAuction / recordBid / settleAuction
    // run the simulated auction of a dev game (online auctions have their own window and calls).
    actions: {
        buy: (id: number) => Promise<ActionResult>;
        sell: (id: number) => Promise<ActionResult>;
        burn: (id: number) => Promise<ActionResult>;
        invest: (id: number) => Promise<ActionResult>;
        transfer: (id: number, toId: string) => Promise<ActionResult>;
        startAuction: (id: number) => ActionResult;
        recordBid: (id: number, bidderId: string, amount: number) => void;
        settleAuction: (id: number, winnerId: string | null, amount: number) => ActionResult;
        // crewOnly: "Call a crew sitdown" (every member must be in your crew).
        callSitdown: (memberIds: string[], crewOnly?: boolean) => Promise<ActionResult>;
        createCrew: (name: string) => Promise<ActionResult>;
        inviteToCrew: (playerId: string) => Promise<ActionResult>;
        leaveCrew: () => Promise<ActionResult>;
        kickFromCrew: (playerId: string) => Promise<ActionResult>;
        // Leave the game ("Flip"): you're out, and the game is over for you.
        flip: () => Promise<ActionResult>;
        // Play: a dev game that opened Offline starts (its clock starts now). Online games start in the lobby.
        start: () => ActionResult;
    };
};

// Other players are simulated until the backend (and agents) exist: they accept crew invites after this long.
const CREW_ANSWER_MS = 1500;
// How many properties a dev game gets from the backend (GET /dev/properties).
const DEV_PROPERTY_COUNT = 10;

// Placeholder until real location: "close by" is the first ten properties on the map (with a parcel).
const nearbyOf = (properties: Property[]) => new Set(properties.filter((p) => p.details != null).slice(0, 10).map((p) => p.id));

export const GameContext = createContext<GameContextValue | null>(null);
const NONE: Property[] = [];

export function GameProvider({ children }: { children: ReactNode }) {
    // The clock survives a reload of /game (it's stored); Start game on the menu resets it to not
    // started. Local games are dev games: Offline (startedAt null) until Play, no time limit after
    // (endsAt null); they end only when you flip.
    const [clock, setClock] = useState(loadClock);
    // The game the menu set up (players, starting balance) with the user's name and icon; started
    // if the stored clock says so (a reload of a started game). Its properties: the ones stored with
    // this game (a reload), else none until they're fetched (below).
    const [state, setState] = useState<GameState>(() => {
        const s = newGameState(loadSettings(), loadSetup());
        const stored = cleanDevProperties(loadDevProperties(), s.players.map((p) => p.id));
        return { ...s, properties: stored ?? [], started: clock.startedAt !== null };
    });
    // Fetching the properties: "loading" until they're in ("ready"), or why they couldn't be.
    const [propertiesLoad, setPropertiesLoad] = useState<{ status: "loading" | "ready" } | { status: "error"; error: string }>(() =>
        state.properties.length ? { status: "ready" } : { status: "loading" },
    );
    // "Clear" in Recent news (lives here so it survives collapsing the sidebar).
    const [newsClearedThrough, setNewsClearedThrough] = useState(0);
    const clearNews = useCallback(async (throughId: number): Promise<ActionResult> => {
        setNewsClearedThrough((c) => Math.max(c, throughId));
        return { ok: true, message: "Cleared." };
    }, []);
    // The latest state, so an action can compute its result synchronously and return it.
    const latest = useRef(state);
    latest.current = state;

    // Runs an action (refused once the game is over) and keeps its new state.
    const commit = useCallback((result: rules.Result): ActionResult => {
        if (!result.ok) return result;
        latest.current = result.state;
        setState(result.state);
        return { ok: true, message: result.message };
    }, []);
    const apply = useCallback((run: (s: GameState) => rules.Result) => commit(rules.play(latest.current, run)), [commit]);

    const updateProperty = useCallback((id: number, changes: Partial<Omit<Property, "id">>) => {
        setState((prev) => ({ ...prev, properties: prev.properties.map((p) => (p.id === id ? { ...p, ...changes } : p)) }));
    }, []);

    // Placeholder until real location (nearbyOf). Set when the properties come in, in their dealt
    // order, so it doesn't shift as entries change.
    const [nearbyIds, setNearbyIds] = useState(() => nearbyOf(state.properties));

    // A new dev game: random real parcels with random states from the backend, dealt to the players
    // (game/devDeal.ts) and stored with the game. No backend, no properties: the map says so.
    useEffect(() => {
        if (propertiesLoad.status !== "loading") return;
        let cancelled = false; // StrictMode's throwaway mount, or the provider unmounting
        void api.devProperties(DEV_PROPERTY_COUNT).then((r) => {
            if (cancelled) return;
            if (!r.ok) {
                setPropertiesLoad({ status: "error", error: r.status === 0 ? "Start the backend to load properties." : `Can't load properties: ${r.error}` });
                return;
            }
            const { meId, players } = latest.current;
            const properties = dealDevProperties(r.data, meId, players.filter((p) => p.id !== meId));
            saveDevProperties(properties);
            setNearbyIds(nearbyOf(properties));
            setState((prev) => ({ ...prev, properties }));
            setPropertiesLoad({ status: "ready" });
        });
        return () => {
            cancelled = true;
        };
    }, [propertiesLoad.status]);
    // The dev market loop: every DEV_MARKET.TICK_MS while the game is in progress (and the properties
    // are in), new unowned listings from the backend and the oldest unsold ones off the market. Each
    // tick also changes the stored deal, so a reload keeps the market. No backend: the tick is skipped
    // (one console warning per outage). Late results are dropped once the tick was cancelled (toggled
    // off, Offline, game over) or the provider unmounted, so nothing is written after leaving /game.
    const [marketOn, setMarketOn] = useState(true);
    const alive = useRef(false);
    useEffect(() => {
        alive.current = true;
        return () => {
            alive.current = false;
        };
    }, []);
    const marketWarned = useRef(false);
    const tickMarket = useCallback(async (cancelled: () => boolean) => {
        const stale = () => cancelled() || !alive.current || !marketCanTick(latest.current);
        if (stale()) return;
        const plan = planTick(latest.current.properties, Math.random);
        let fetched: DevProperty[] = [];
        if (plan.fetch > 0) {
            const r = await api.devProperties(plan.fetch, "vacant");
            if (stale()) return;
            if (!r.ok) {
                if (!marketWarned.current) console.warn(`Dev market loop: skipping ticks until the backend answers (${r.error}).`);
                marketWarned.current = true;
                return;
            }
            marketWarned.current = false;
            fetched = r.data;
        }
        const { state: next, change } = marketTick(latest.current, fetched, plan.remove, Date.now());
        latest.current = next;
        setState(next);
        const stored = cleanDevProperties(loadDevProperties(), next.players.map((p) => p.id));
        if (stored) saveDevProperties(applyMarketChange(stored, change));
    }, []);
    const marketRuns = marketOn && propertiesLoad.status === "ready" && marketCanTick(state);
    useEffect(() => {
        if (!marketRuns) return;
        let cancelled = false;
        const timer = setInterval(() => void tickMarket(() => cancelled), DEV_MARKET.TICK_MS);
        return () => {
            cancelled = true;
            clearInterval(timer);
        };
    }, [marketRuns, tickMarket]);
    const canTick = propertiesLoad.status === "ready" && marketCanTick(state);
    const devMarket = useMemo(
        () => ({ on: marketOn, setOn: setMarketOn, refresh: () => void tickMarket(() => false), canTick }),
        [marketOn, tickMarket, canTick],
    );

    const loadingProperties = useMemo(
        () =>
            propertiesLoad.status === "ready"
                ? undefined
                : { error: propertiesLoad.status === "error" ? propertiesLoad.error : null, retry: () => setPropertiesLoad({ status: "loading" }) },
        [propertiesLoad],
    );

    const actions = useMemo<GameContextValue["actions"]>(() => {
        const nearby = (id: number) => nearbyIds.has(id);
        return {
            buy: async (id) => apply((s) => rules.buy(s, id, nearby(id))),
            sell: async (id) => apply((s) => rules.sell(s, id)),
            burn: async (id) => apply((s) => rules.burn(s, id, Math.random)),
            invest: async (id) => apply((s) => rules.invest(s, id)),
            transfer: async (id, toId) => apply((s) => rules.transfer(s, id, toId)),
            startAuction: (id) => apply((s) => rules.startAuction(s, id)),
            recordBid: (id, bidderId, amount) =>
                apply((s) => ({ ok: true, state: rules.recordBid(s, id, bidderId, amount), message: "" })),
            settleAuction: (id, winnerId, amount) => apply((s) => rules.settleAuction(s, id, winnerId, amount)),
            callSitdown: async (memberIds) => apply((s) => rules.callSitdown(s, memberIds)),
            createCrew: async (name) => apply((s) => rules.createCrew(s, name, crypto.randomUUID())),
            inviteToCrew: async (playerId) => {
                const result = apply((s) => rules.inviteToCrew(s, playerId));
                const crewId = rules.crewOf(latest.current, latest.current.meId)?.id;
                // They say yes after a moment (a no-op if the crew was dissolved or they were kicked meanwhile).
                if (result.ok && crewId) setTimeout(() => apply((s) => rules.acceptCrewInvite(s, crewId, playerId)), CREW_ANSWER_MS);
                return result;
            },
            leaveCrew: async () => apply((s) => rules.leaveCrew(s)),
            kickFromCrew: async (playerId) => apply((s) => rules.kickFromCrew(s, playerId)),
            flip: async () => commit(rules.endGame(latest.current, "flipped", Date.now())),
            start: () => {
                const result = commit(rules.startGame(latest.current));
                if (result.ok) setClock(startClockNow());
                return result;
            },
        };
    }, [apply, commit, nearbyIds]);

    // Lookups are rebuilt only when the state changes.
    const value = useMemo<GameContextValue>(() => {
        const playersById = new Map(state.players.map((p) => [p.id, p]));
        const byId = new Map(state.properties.map((p) => [p.id, p]));
        const byOwner = new Map<string, Property[]>();
        for (const p of state.properties) {
            if (p.owned_by === null) continue;
            const owned = byOwner.get(p.owned_by);
            if (owned) owned.push(p);
            else byOwner.set(p.owned_by, [p]);
        }
        return {
            mode: "local",
            me: playersById.get(state.meId)!,
            others: state.players.filter((p) => p.id !== state.meId),
            players: state.players,
            getPlayer: (id) => playersById.get(id),
            properties: state.properties,
            getProperty: (id) => byId.get(id),
            propertiesOf: (playerId) => byOwner.get(playerId) ?? NONE,
            isNearby: (id) => nearbyIds.has(id),
            updateProperty,
            news: state.news,
            newsClearedThrough,
            clearNews,
            debugProperties: state.properties,
            loadingProperties,
            devMarket,
            clock,
            over: state.over,
            crews: state.crews,
            crewOf: (playerId) => rules.crewOf(state, playerId),
            crewInvitePending: (playerId) => {
                const mine = rules.crewOf(state, state.meId);
                return !!mine && state.crewInvites.some((i) => i.crewId === mine.id && i.playerId === playerId);
            },
            actions,
        };
    }, [state, clock, updateProperty, actions, nearbyIds, newsClearedThrough, clearNews, loadingProperties, devMarket]);

    return <GameContext.Provider value={value}>{children}</GameContext.Provider>;
}

export function useGame(): GameContextValue {
    const context = useContext(GameContext);
    if (!context) throw new Error("useGame must be used inside <GameProvider>");
    return context;
}

// The property part of the game, for components that only need property entries.
export function useProperties() {
    const { properties, getProperty, propertiesOf, updateProperty, isNearby } = useGame();
    return { properties, getProperty, propertiesOf, updateProperty, isNearby };
}
