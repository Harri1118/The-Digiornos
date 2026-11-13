import { useCallback, useEffect, useMemo, useReducer, useRef, useState, type ReactNode } from "react";
import type { Property } from "@/entities/property/property";
import { GameContext, type ActionResult, type GameContextValue } from "@/context/gameContext";
import { Link, navigate } from "@/lib/navigation";
import { setMenuNote } from "@/lib/menuNote";
import { api, type Auction, type AuctionResult, type DmThread, type Parcel, type Result, type ServerActionResult, type ServerChatMessage, type Snapshot } from "./api";
import { addEventParcels, addNews, missingParcels, toClock, toCrew, toGameOver, toNews, toNewsItem, toPlayer, toProperty, toStandings } from "./mapping";
import { dropSession, useSession } from "./session";
import { useGameEvents } from "./useGameEvents";
import type { EventHandlers, StopReason } from "./live";
import type { NewsItem } from "@/data/sampleNews";
import { channelKey, emptySocial, socialReducer, type Channel } from "./social";
import { OnlineContext, type OnlineApi, type OnlineResult } from "./onlineContext";

// An online game (/game/<id>): the server's snapshot is the game, kept current by its live events
// (useGameEvents: the WebSocket). Event types handled in place update their own state (`handlers`:
// news, chat, DM requests and answers, sitdown endings, crew invites I sent); every other or unknown
// type (crew, sitdown, auction, bid, penalty, property, player, presence, game_over…) refetches the
// snapshot, debounced. The snapshot is polled only while the socket is down. Actions are REST calls
// whose answers are merged in at once; the server's message or error text is what callers show.
// Parcel details (address, borough, coordinates…) come from the backend by BBL (POST /games/:id/parcels),
// fetched once each on load; parcels that enter the game later arrive in the join / market events.
// GameContext carries what dev games share; OnlineContext (useOnline) what only online games have.

const POLL_MS = 2000;
const NONE: Property[] = [];
const notOnline = (): ActionResult => ({ ok: false, error: "Online games start in the lobby." });

// Why the game can't be shown (instead of the game).
type Problem = { title: string; text: string } | null;

export function OnlineGameProvider({ gameId, children }: { gameId: string; children: ReactNode }) {
  const session = useSession();
  const token = session?.token ?? null;
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [problem, setProblem] = useState<Problem>(null);
  // The first snapshot's last_event_id: the socket's first cursor (null until it's read).
  const [after, setAfter] = useState<number | null>(null);
  // News that arrived as live events (merged with the snapshot's latest 15; oldest first, each once).
  const [liveNews, setLiveNews] = useState<NewsItem[]>([]);
  const [social, dispatch] = useReducer(socialReducer, emptySocial);
  // Parcel details by BBL; `parcelsVersion` re-renders when new ones arrive.
  const parcels = useRef(new Map<number, Parcel>());
  const [parcelsVersion, setParcelsVersion] = useState(0);
  const fetchingParcels = useRef(false);
  const meRef = useRef<string>("");
  meRef.current = snapshot?.me ?? "";

  const loadParcels = useCallback(async (s: Snapshot) => {
    if (fetchingParcels.current || !token) return;
    const batches = missingParcels(s.properties, parcels.current);
    if (!batches.length) return;
    fetchingParcels.current = true;
    for (const batch of batches) {
      const r = await api.parcels(token, gameId, batch);
      if (!r.ok) break; // the server can't get them: addresses show as BBLs, retried on the next refetch
      for (const p of r.data) parcels.current.set(p.BBL, p);
    }
    fetchingParcels.current = false;
    setParcelsVersion((v) => v + 1);
  }, [token, gameId]);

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

  // DM threads aren't in the snapshot: loaded once, then kept by events (and reloaded on a reconnect).
  const loadThreads = useCallback(async () => {
    if (!token) return;
    const r = await api.listDms(token, gameId);
    if (r.ok) dispatch({ type: "threads", threads: r.data.threads });
  }, [token, gameId]);

  const refreshRef = useRef(refresh);
  refreshRef.current = refresh;
  const ended = snapshot?.game.status === "ended";
  const endedRef = useRef(false);
  endedRef.current = ended;

  // The first snapshot (its last_event_id starts the socket) and the DM threads.
  useEffect(() => {
    void refreshRef.current();
    void loadThreads();
  }, [token, gameId, loadThreads]);

  // Events handled in place, by type; "refetch" when the snapshot changed too. The rest refetch.
  const handlers = useMemo<EventHandlers>(() => {
    const social = (_payload: unknown, frame: Parameters<NonNullable<EventHandlers[string]>>[1]) => {
      dispatch({ type: "event", frame, me: meRef.current });
    };
    // A join or market refresh carries the new properties' parcels: cached at once, then the refetch.
    const withParcels = (payload: unknown) => {
      if (addEventParcels(payload, parcels.current)) setParcelsVersion((v) => v + 1);
      return "refetch" as const;
    };
    return {
      property: withParcels,
      player: withParcels,
      news: (payload, frame) => {
        const item = toNewsItem(payload, frame.created_at);
        if (item) setLiveNews((feed) => addNews(feed, [item]));
      },
      chat: social,
      // A request / answer also changes `my_invites` (pending requests to me).
      dm_request: (p, f) => (social(p, f), "refetch"),
      dm_answer: (p, f) => (social(p, f), "refetch"),
      // The sitdown's messages are dropped here; the snapshot's sitdown lists change too.
      sitdown_ended: (p, f) => (social(p, f), "refetch"),
      crew_invite: (p, f) => (social(p, f), "refetch"),
    };
  }, []);
  const onStop = useCallback((reason: StopReason) => {
    if (reason === "unauthorized") dropSession();
    else if (reason === "forbidden") setProblem({ title: "You're not in this game", text: "Join it from the menu's online games first." });
    // Gone: torn down after it ended (keep the final standings on screen), or gone mid-game.
    else if (!endedRef.current) {
      setMenuNote("That game is over and was cleared from the server.");
      navigate("/");
    }
  }, []);
  const live = useGameEvents({
    gameId,
    token,
    after,
    handlers,
    refetch: () => void refreshRef.current(),
    onReconnect: () => void loadThreads(),
    onStop,
  });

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
        players: s.players.map((p) => (p.id === r.player.id ? { ...p, ...r.player } : p)),
        properties: s.properties.map((p) => (p.bbl === r.property.bbl ? r.property : p)),
      },
    );
  }, []);

  // One REST call: the server's answer, or its error text (a 401 drops the session).
  const call = useCallback(
    async <T,>(fn: (t: string) => Promise<Result<T>>, onOk?: (data: T) => void): Promise<OnlineResult<T>> => {
      if (!token) return { ok: false, error: "Log in to play online." };
      const r = await fn(token);
      if (!r.ok) {
        if (r.status === 401) dropSession();
        return { ok: false, error: r.error };
      }
      onOk?.(r.data);
      const message = (r.data as { message?: unknown } | null)?.message;
      return { ok: true, message: typeof message === "string" ? message : "", data: r.data };
    },
    [token],
  );
  // A call whose effects arrive as events and in the next snapshot: refetch soon after it succeeds.
  const callAndRefresh = useCallback(
    async <T,>(fn: (t: string) => Promise<Result<T>>): Promise<ActionResult> => {
      const r = await call(fn, () => void refreshRef.current());
      return r.ok ? { ok: true, message: r.message } : r;
    },
    [call],
  );

  const run = useCallback(
    async (fn: (t: string) => ReturnType<typeof api.act>): Promise<ActionResult> => {
      const r = await call(fn, mergeResult);
      return r.ok ? { ok: true, message: r.message } : r;
    },
    [call, mergeResult],
  );

  const actions = useMemo<GameContextValue["actions"]>(
    () => ({
      buy: (id) => run((t) => api.act(t, gameId, id, "buy")),
      sell: (id) => run((t) => api.act(t, gameId, id, "sell")),
      burn: (id) => run((t) => api.act(t, gameId, id, "burn")),
      invest: (id) => run((t) => api.act(t, gameId, id, "invest")),
      transfer: (id, toId) => run((t) => api.transfer(t, gameId, id, toId)),
      // The dev game's simulated auction; online auctions use OnlineContext.auction.
      startAuction: notOnline,
      recordBid: () => {},
      settleAuction: notOnline,
      callSitdown: (memberIds, crewOnly = false) => callAndRefresh((t) => api.callSitdown(t, gameId, memberIds, crewOnly)),
      createCrew: (name) => callAndRefresh((t) => api.createCrew(t, gameId, name)),
      inviteToCrew: async (playerId) => {
        const r = await call(
          (t) => api.inviteToCrew(t, gameId, playerId),
          (d) => dispatch({ type: "crewInviteSent", toPlayerId: playerId, inviteId: d.invite.id }),
        );
        return r.ok ? { ok: true, message: r.message } : r;
      },
      leaveCrew: () => callAndRefresh((t) => api.leaveCrew(t, gameId)),
      kickFromCrew: (playerId) => callAndRefresh((t) => api.kickFromCrew(t, gameId, playerId)),
      // Online games are started by the host in the lobby (no Play button online).
      start: notOnline,
      // Out for good; the game may end right away (last one standing). Events / a refetch bring the rest.
      flip: async () => {
        const r = await call(
          (t) => api.flip(t, gameId),
          (d) => {
            setSnapshot((s) => s && { ...s, game: d.game, players: s.players.map((p) => (p.id === d.player.id ? { ...p, ...d.player } : p)) });
            void refreshRef.current();
          },
        );
        return r.ok ? { ok: true, message: r.message } : r;
      },
    }),
    [run, call, callAndRefresh, gameId],
  );

  // The latest 15 from the snapshot plus what arrived live, each once.
  const news = useMemo(() => addNews((snapshot?.news ?? []).map(toNews), liveNews), [snapshot?.news, liveNews]);
  const clearNews = useCallback(
    async (throughId: number): Promise<ActionResult> => {
      const r = await call(
        (t) => api.clearNews(t, gameId, throughId),
        (d) => setSnapshot((s) => s && { ...s, news_cleared_through: d.news_cleared_through }),
      );
      return r.ok ? { ok: true, message: "Cleared." } : r;
    },
    [call, gameId],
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
    const crews = (snapshot.crews ?? []).map(toCrew);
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
      news,
      newsClearedThrough: snapshot.news_cleared_through ?? 0,
      clearNews,
      // TEMPORARY (Properties JSON tab): the properties as mapped: game state + the whole parcel.
      debugProperties: properties,
      clock: toClock(snapshot.game),
      over: toGameOver(snapshot.game, snapshot.players.find((p) => p.id === snapshot.me), Date.now()),
      finalStandings: snapshot.standings ? toStandings(snapshot.standings, players, properties) : undefined,
      crews,
      crewOf: (playerId) => crews.find((c) => c.memberIds.includes(playerId)),
      crewInvitePending: (playerId) => playerId in social.sentCrewInvites,
      actions,
    };
    // parcelsVersion: new parcel details arrived (they live in a ref).
  }, [snapshot, parcelsVersion, actions, news, clearNews, social.sentCrewInvites]);

  // ---- online-only: DMs, sitdowns, invites, auctions, news pages, status cards ----
  const onlineApi = useMemo<OnlineApi | null>(() => {
    if (!snapshot) return null;
    const g = gameId;
    const sent = (channel: Channel) => (d: { message: ServerChatMessage }) => dispatch({ type: "sent", channel, message: d.message });
    const thread = (d: { thread: DmThread }) => dispatch({ type: "thread", thread: d.thread });
    const plain = async <T,>(p: Promise<OnlineResult<T>>): Promise<OnlineResult> => {
      const r = await p;
      return r.ok ? { ok: true, message: r.message, data: undefined } : r;
    };
    const auctionCall = async (fn: (t: string) => Promise<Result<AuctionResult>>): Promise<OnlineResult<Auction>> => {
      const r = await call(fn, () => void refreshRef.current());
      return r.ok ? { ok: true, message: r.message, data: r.data.auction } : r;
    };
    return {
      gameId,
      meId: snapshot.me,
      social,
      invites: snapshot.my_invites ?? { crews: [], sitdowns: [], dms: [] },
      mySitdowns: snapshot.my_sitdowns ?? [],
      auctions: snapshot.auctions ?? [],
      penalties: snapshot.penalties ?? null,
      secondsPerGameHour: snapshot.game.seconds_per_game_hour,
      dm: {
        request: (pid, pitch) => plain(call((t) => api.requestDm(t, g, pid, pitch), thread)),
        answer: (pid, answer) =>
          plain(call((t) => api.answerDm(t, g, pid, answer), (d) => (thread(d), void refreshRef.current()))),
        send: (pid, kind, body) => plain(call((t) => api.sendDm(t, g, pid, kind, body), sent({ kind: "dm", playerId: pid }))),
      },
      sitdown: {
        answer: (sid, answer) => plain(call((t) => api.sitdownAction(t, g, sid, answer), () => void refreshRef.current())),
        leave: (sid) => plain(call((t) => api.sitdownAction(t, g, sid, "leave"), () => void refreshRef.current())),
        salute: (sid) => plain(call((t) => api.sitdownAction(t, g, sid, "salute"), () => void refreshRef.current())),
        send: (sid, kind, body) => plain(call((t) => api.sendSitdown(t, g, sid, kind, body), sent({ kind: "sitdown", sitdownId: sid }))),
      },
      loadHistory: async (channel, older = false) => {
        const key = channelKey(channel);
        const before = older ? social.older[key] : undefined;
        if (older && !before) return { ok: true, message: "", data: undefined };
        const r = await call<{ messages: ServerChatMessage[]; next_before: string | null }>((t) =>
          channel.kind === "dm" ? api.dmMessages(t, g, channel.playerId, before ?? undefined) : api.sitdownMessages(t, g, channel.sitdownId, before ?? undefined),
        );
        if (!r.ok) return r;
        dispatch({ type: "history", channel, messages: r.data.messages, nextBefore: r.data.next_before });
        return { ok: true, message: "", data: undefined };
      },
      setOpen: (channel, open) => dispatch({ type: "open", channel, open }),
      answerCrewInvite: (iid, answer) => plain(call((t) => api.answerCrewInvite(t, g, iid, answer), () => void refreshRef.current())),
      auction: {
        start: (bbl) => auctionCall((t) => api.startAuction(t, g, bbl)),
        bid: (aid, amount) => auctionCall((t) => api.bid(t, g, aid, amount)),
        pass: (aid) => auctionCall((t) => api.pass(t, g, aid)),
        get: async (aid) => {
          const r = await call((t) => api.getAuction(t, g, aid));
          return r.ok ? { ok: true, message: "", data: r.data } : r;
        },
      },
      newsPage: async (before) => {
        const r = await call((t) => api.news(t, g, before));
        return r.ok ? { ok: true, message: "", data: { news: r.data.news, nextBefore: r.data.next_before } } : r;
      },
      statusCard: async (target, share) => {
        const r = await call(
          (t) => api.statusCard(t, g, target, share && (share.kind === "dm" ? { player_id: share.playerId } : { sitdown_id: share.sitdownId })),
          (d) => d.message && share && dispatch({ type: "sent", channel: share, message: d.message }),
        );
        return r.ok ? { ok: true, message: "", data: r.data } : r;
      },
    };
  }, [snapshot, social, call, gameId]);

  if (!session) return <OnlineProblem title="Log in to play online" text="Your session ended. Log in again from the menu." />;
  if (problem) return <OnlineProblem {...problem} />;
  if (!value || !onlineApi) return <div className="screen-loading">Loading the game…</div>;
  return (
    <GameContext.Provider value={value}>
      <OnlineContext.Provider value={onlineApi}>{children}</OnlineContext.Provider>
    </GameContext.Provider>
  );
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
