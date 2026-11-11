import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Property } from "@/entities/property/property";
import type { Player } from "@/entities/player/player";
import type { NewsItem } from "@/data/sampleNews";
import { loadOrStartClock, loadSettings, loadSetup, newGameState, type GameClock } from "@/game/setup";
import * as rules from "@/game/rules";
import type { Crew, GameOver, GameState, Visibility } from "@/game/rules";

// What every action returns, so callers can show it: a success message or why it was refused.
export type ActionResult = { ok: true; message: string } | { ok: false; error: string };

type GameContextValue = {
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

    // When the game started and ends (endsAt null: a dev game, no time limit).
    clock: GameClock;
    // Set once the game is over (time ran out, or you flipped); every action is refused after that.
    over: GameOver | undefined;

    // Crews (clans). Everyone starts in none.
    crews: Crew[];
    crewOf: (playerId: string) => Crew | undefined;
    // An invite from my crew to this player is waiting for their answer.
    crewInvitePending: (playerId: string) => boolean;

    // Game actions by the current player (rules in game/rules.ts). Run on this screen for now;
    // the backend will run them for real.
    actions: {
        buy: (id: number) => ActionResult;
        sell: (id: number) => ActionResult;
        burn: (id: number) => ActionResult;
        invest: (id: number) => ActionResult;
        transfer: (id: number, toId: string) => ActionResult;
        startAuction: (id: number, visibility: Visibility) => ActionResult;
        recordBid: (id: number, bidderId: string, amount: number, visibility: Visibility) => void;
        settleAuction: (id: number, winnerId: string | null, amount: number) => ActionResult;
        callSitdown: (memberIds: string[]) => ActionResult;
        createCrew: (name: string) => ActionResult;
        inviteToCrew: (playerId: string) => ActionResult;
        leaveCrew: () => ActionResult;
        kickFromCrew: (playerId: string) => ActionResult;
        // Leave the game ("Flip"): you're out, and the game is over for you.
        flip: () => ActionResult;
    };
};

// Other players are simulated until the backend (and agents) exist: they accept crew invites after this long.
const CREW_ANSWER_MS = 1500;

const GameContext = createContext<GameContextValue | null>(null);
const NONE: Property[] = [];

// The game the menu set up (players, starting balance) with the user's name and icon.
const initialState = (): GameState => newGameState(loadSettings(), loadSetup());

export function GameProvider({ children }: { children: ReactNode }) {
    // Sample game for now; the backend's game snapshot replaces this.
    const [state, setState] = useState(initialState);
    // The clock survives a reload of /game (it's stored); Start game on the menu resets it.
    const [clock] = useState(() => loadOrStartClock(loadSetup()));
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

    // Time's up: the game ends at the clock's end time (right away if a reload comes after it).
    useEffect(() => {
        if (clock.endsAt === null) return; // dev game: never ends on time
        const end = () => commit(rules.endGame(latest.current, "time", clock.endsAt!));
        const id = setTimeout(end, Math.max(0, clock.endsAt - Date.now()));
        return () => clearTimeout(id);
    }, [clock, commit]);

    const updateProperty = useCallback((id: number, changes: Partial<Omit<Property, "id">>) => {
        setState((prev) => ({ ...prev, properties: prev.properties.map((p) => (p.id === id ? { ...p, ...changes } : p)) }));
    }, []);

    // Nearby uses the original catalogue order, so it doesn't shift as entries change.
    const nearbyIds = useMemo(
        () => new Set(state.properties.filter((p) => p.rawObj.location != null).slice(0, 10).map((p) => p.id)),
        [],
    );

    const actions = useMemo<GameContextValue["actions"]>(() => {
        const nearby = (id: number) => nearbyIds.has(id);
        return {
            buy: (id) => apply((s) => rules.buy(s, id, nearby(id))),
            sell: (id) => apply((s) => rules.sell(s, id)),
            burn: (id) => apply((s) => rules.burn(s, id, Math.random)),
            invest: (id) => apply((s) => rules.invest(s, id)),
            transfer: (id, toId) => apply((s) => rules.transfer(s, id, toId)),
            startAuction: (id, visibility) => apply((s) => rules.startAuction(s, id, visibility)),
            recordBid: (id, bidderId, amount, visibility) =>
                apply((s) => ({ ok: true, state: rules.recordBid(s, id, bidderId, amount, visibility), message: "" })),
            settleAuction: (id, winnerId, amount) => apply((s) => rules.settleAuction(s, id, winnerId, amount)),
            callSitdown: (memberIds) => apply((s) => rules.callSitdown(s, memberIds)),
            createCrew: (name) => apply((s) => rules.createCrew(s, name, crypto.randomUUID())),
            inviteToCrew: (playerId) => {
                const result = apply((s) => rules.inviteToCrew(s, playerId));
                const crewId = rules.crewOf(latest.current, latest.current.meId)?.id;
                // They say yes after a moment (a no-op if the crew was dissolved or they were kicked meanwhile).
                if (result.ok && crewId) setTimeout(() => apply((s) => rules.acceptCrewInvite(s, crewId, playerId)), CREW_ANSWER_MS);
                return result;
            },
            leaveCrew: () => apply((s) => rules.leaveCrew(s)),
            kickFromCrew: (playerId) => apply((s) => rules.kickFromCrew(s, playerId)),
            flip: () => commit(rules.endGame(latest.current, "flipped", Date.now())),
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
    }, [state, clock, updateProperty, actions, nearbyIds]);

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
