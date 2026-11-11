import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Property } from "@/entities/property/property";
import { GameContext, ONLINE_ONLY_MESSAGE, type ActionResult, type GameContextValue } from "@/context/gameContext";
import { Link, navigate } from "@/lib/navigation";
import { setMenuNote } from "@/lib/menuNote";
import { api, type Parcel, type ServerActionResult, type Snapshot } from "./api";
import { addNews, missingParcels, toClock, toGameOver, toNewsItem, toPlayer, toProperty, toStandings } from "./mapping";
import { dropSession, useSession } from "./session";
import { useGameEvents } from "./useGameEvents";
import type { EventHandlers, StopReason } from "./live";
import type { NewsItem } from "@/data/sampleNews";

// An online game (/game/<id>): the server's snapshot is the game, kept current by its live events
// (useGameEvents: the WebSocket). Events handled in place update their own state (news now; chat,
// sitdowns, invites and auctions plug into `handlers` per type); any other event refetches the
// snapshot (debounced). The snapshot is polled only while the socket is down. Actions are REST calls
// whose results are merged in right away. Parcel details (address, borough…) come from the parcel
// API by BBL, fetched once each.
// Features not wired online yet (auctions, sitdowns, chat, crews) refuse with ONLINE_ONLY_MESSAGE.

const POLL_MS = 2000;
const NONE: Property[] = [];
const notYet = (): ActionResult => ({ ok: false, error: ONLINE_ONLY_MESSAGE });

// Why the game can't be shown (instead of the game).
type Problem = { title: string; text: string } | null;

export function OnlineGameProvider({ gameId, children }: { gameId: string; children: ReactNode }) {
  const session = useSession();
  const token = session?.token ?? null;
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [problem, setProblem] = useState<Problem>(null);
  // The first snapshot's last_event_id: the socket's first cursor (null until it's read).
  const [after, setAfter] = useState<number | null>(null);
  // News that arrived as live events (oldest first, each once).
  const [news, setNews] = useState<NewsItem[]>([]);
  // Parcel details by BBL; `parcelsVersion` re-renders when new ones arrive.
  const parcels = useRef(new Map<number, Parcel>());
  const [parcelsVersion, setParcelsVersion] = useState(0);
  const fetchingParcels = useRef(false);

  const loadParcels = useCallback(async (s: Snapshot) => {
    if (fetchingParcels.current) return;
    const batches = missingParcels(s.properties, parcels.current);
    if (!batches.length) return;
    fetchingParcels.current = true;
    for (const batch of batches) {
      const r = await api.parcels(batch);
      if (!r.ok) break; // the parcel API is down: addresses show as BBLs, retried on the next poll
      for (const p of r.data) parcels.current.set(p.BBL, p);
    }
    fetchingParcels.current = false;
    setParcelsVersion((v) => v + 1);
  }, []);

  const refresh = useCallback(async () => {
    if (!token) return;
    const r = await api.snapshot(token, gameId);
    if (r.ok) {
      setSnapshot(r.data);
      setProblem(null);
      setAfter((a) => a ?? r.data.last_event_id ?? 0);
      void loadParcels(r.data);
      return;
    }
    if (r.status === 401) {
      dropSession();
      return;
    }
    if (r.status === 404) {
      // Ended and cleared from the server (or never existed): back to the menu with a note.
      setMenuNote("That game is over and was cleared from the server.");
      navigate("/");
      return;
    }
    if (r.status === 403) setProblem({ title: "You're not in this game", text: "Join it from the menu's online games first." });
    // Other failures (server unreachable for a moment): keep the last snapshot and try again.
    else if (!snapshot) setProblem({ title: "Can't load the game", text: r.error });
  }, [token, gameId, loadParcels, snapshot]);

  const refreshRef = useRef(refresh);
  refreshRef.current = refresh;
  const ended = snapshot?.game.status === "ended";
  const endedRef = useRef(false);
  endedRef.current = ended;

  // The first snapshot (its last_event_id starts the socket).
  useEffect(() => {
    void refreshRef.current();
  }, [token, gameId]);

  // Events handled in place, by type (social / economy events plug in here); the rest refetch.
  const handlers = useMemo<EventHandlers>(
    () => ({
      news: (payload, frame) => {
        const item = toNewsItem(payload, frame.created_at);
        if (item) setNews((feed) => addNews(feed, [item]));
      },
    }),
    [],
  );
  const onStop = useCallback((reason: StopReason) => {
    if (reason === "unauthorized") dropSession();
    else if (reason === "forbidden") setProblem({ title: "You're not in this game", text: "Join it from the menu's online games first." });
    // Gone: torn down after it ended (keep the final standings on screen), or gone mid-game.
    else if (!endedRef.current) {
      setMenuNote("That game is over and was cleared from the server.");
      navigate("/");
    }
  }, []);
  const live = useGameEvents({ gameId, token, after, handlers, refetch: () => void refreshRef.current(), onStop });

  // Poll only while the socket is down (it's retrying), and not once the game has ended: the final
  // snapshot stays on screen even after the server clears the game.
  useEffect(() => {
    if (live !== "down" || ended) return;
    const id = setInterval(() => void refreshRef.current(), POLL_MS);
    return () => clearInterval(id);
  }, [live, ended]);

  // An action's answer has my player and the property as they are now: merge them in at once.
  const mergeResult = useCallback((r: ServerActionResult) => {
    setSnapshot((s) =>
      s && {
        ...s,
        players: s.players.map((p) => (p.id === r.player.id ? r.player : p)),
        properties: s.properties.map((p) => (p.bbl === r.property.bbl ? r.property : p)),
      },
    );
  }, []);

  const run = useCallback(
    async (call: (token: string) => ReturnType<typeof api.act>): Promise<ActionResult> => {
      if (!token) return { ok: false, error: "Log in to play online." };
      const r = await call(token);
      if (!r.ok) {
        if (r.status === 401) dropSession();
        return { ok: false, error: r.error };
      }
      mergeResult(r.data);
      return { ok: true, message: r.data.message };
    },
    [token, mergeResult],
  );

  const actions = useMemo<GameContextValue["actions"]>(
    () => ({
      buy: (id) => run((t) => api.act(t, gameId, id, "buy")),
      sell: (id) => run((t) => api.act(t, gameId, id, "sell")),
      burn: (id) => run((t) => api.act(t, gameId, id, "burn")),
      invest: (id) => run((t) => api.act(t, gameId, id, "invest")),
      transfer: (id, toId) => run((t) => api.transfer(t, gameId, id, toId)),
      startAuction: notYet,
      recordBid: () => {},
      settleAuction: notYet,
      callSitdown: notYet,
      createCrew: notYet,
      inviteToCrew: notYet,
      leaveCrew: notYet,
      kickFromCrew: notYet,
      // Online games are started by the host in the lobby (no Play button online).
      start: notYet,
      // Out for good; the game may end right away (last one standing). Events / a refetch bring the rest.
      flip: async () => {
        if (!token) return { ok: false, error: "Log in to play online." };
        const r = await api.flip(token, gameId);
        if (!r.ok) {
          if (r.status === 401) dropSession();
          return { ok: false, error: r.error };
        }
        setSnapshot((s) => s && { ...s, game: r.data.game, players: s.players.map((p) => (p.id === r.data.player.id ? r.data.player : p)) });
        void refreshRef.current();
        return { ok: true, message: r.data.message };
      },
    }),
    [run, gameId, token],
  );

  const value = useMemo<GameContextValue | null>(() => {
    if (!snapshot) return null;
    const players = snapshot.players.map(toPlayer);
    const me = players.find((p) => p.id === snapshot.me);
    if (!me) return null;
    const properties = snapshot.properties.map((p) => toProperty(p, parcels.current.get(p.bbl)));
    const byId = new Map(properties.map((p) => [p.id, p]));
    const byOwner = new Map<string, Property[]>();
    for (const p of properties) {
      if (p.owned_by === null) continue;
      byOwner.set(p.owned_by, [...(byOwner.get(p.owned_by) ?? []), p]);
    }
    const playersById = new Map(players.map((p) => [p.id, p]));
    return {
      mode: "online",
      me,
      others: players.filter((p) => p.id !== me.id),
      players,
      getPlayer: (id) => playersById.get(id),
      properties,
      getProperty: (id) => byId.get(id),
      propertiesOf: (playerId) => byOwner.get(playerId) ?? NONE,
      // No player locations online yet: nothing is close by.
      isNearby: () => false,
      // The server is the source of truth; the next snapshot replaces any local change.
      updateProperty: () => {},
      // From live events since the page opened (the snapshot's own news list comes with the social contract).
      news,
      // TEMPORARY (Properties JSON tab): the server's property merged with its parcel-API details.
      debugProperties: snapshot.properties.map((p) => ({ ...p, parcel: parcels.current.get(p.bbl) ?? null })),
      clock: toClock(snapshot.game),
      over: toGameOver(snapshot.game, snapshot.players.find((p) => p.id === snapshot.me), Date.now()),
      finalStandings: snapshot.standings ? toStandings(snapshot.standings, players, properties) : undefined,
      crews: [],
      crewOf: () => undefined,
      crewInvitePending: () => false,
      actions,
    };
    // parcelsVersion: new parcel details arrived (they live in a ref).
  }, [snapshot, parcelsVersion, actions, news]);

  if (!session) return <OnlineProblem title="Log in to play online" text="Your session ended. Log in again from the menu." />;
  if (problem) return <OnlineProblem {...problem} />;
  if (!value) return <div className="screen-loading">Loading the game…</div>;
  return <GameContext.Provider value={value}>{children}</GameContext.Provider>;
}

function OnlineProblem({ title, text }: { title: string; text: string }) {
  return (
    <div className="screen-loading">
      <div className="screen-problem" role="alert">
        <h1 className="screen-problem-title">{title}</h1>
        <p className="screen-problem-text">{text}</p>
        <Link to="/" className="menu-btn menu-btn-primary">
          Back to menu
        </Link>
      </div>
    </div>
  );
}
