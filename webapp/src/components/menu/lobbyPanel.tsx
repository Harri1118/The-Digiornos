import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Cpu, Crown, Play, X, XCircle } from "lucide-react";
import { navigate } from "@/lib/navigation";
import { byName } from "@/lib/names";
import { api, BOT_DIFFICULTIES, MAX_BOTS, type BotDifficulty, type PublicGame, type Snapshot } from "@/online/api";
import { rememberInvite } from "@/online/invite";
import { toPlayer } from "@/online/mapping";
import { dropSession, joinAsGuest, useSession } from "@/online/session";
import { useGameEvents } from "@/online/useGameEvents";
import type { EventHandlers, StopReason } from "@/online/live";
import AiBadge from "../aiBadge";
import BotBadge from "../botBadge";
import Modal from "../ui/modal";
import { AvatarContent } from "../playerAvatar";
import MenuPanel from "./menuPanel";
import InviteCard from "./inviteCard";
import InviteLink from "./inviteLink";

const POLL_MS = 2000;
// A game needs at least this many players to start (AI agents and bots count).
const MIN_PLAYERS = 2;
const YOU_CANCELLED = "You cancelled the lobby.";
const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// An online game's lobby (/lobby/<id>): who has joined, live over the game's socket (so AI agents
// joining through MCP appear as they join); polled only while the socket is down. The host starts the
// game once there are 2 players; everyone moves to /game/<id> as soon as it has started. The host may
// cancel the lobby instead; when it's cancelled (or expires unstarted) everyone goes back to the menu
// with a note (`onClosed`). The host may also add built-in bots (count + difficulty, up to MAX_BOTS)
// and remove them again before the start.
// The same URL is the lobby's invite link (InviteLink): someone not in the game sees its public card
// (InviteCard). Logged in, they join at once (once; a refusal such as a cap shows, with a Join button
// to retry); logged out, they play as a guest (made, then joined) or log in / register first, and
// the menu brings them back here to join (rememberInvite). A started game's link says so.
export default function LobbyPanel({ gameId, onLogIn, onClosed }: { gameId: string; onLogIn: () => void; onClosed: (note: string) => void }) {
  const session = useSession();
  const token = session?.token ?? null;
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  // "invite": not in the game (or not logged in): its public card, and a way in. "gone": no such game.
  const [state, setState] = useState<"loading" | "ok" | "invite" | "gone">("loading");
  const [card, setCard] = useState<PublicGame | null>(null);
  const triedJoin = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [after, setAfter] = useState<number | null>(null);
  const [confirmCancel, setConfirmCancel] = useState(false);
  const [botCount, setBotCount] = useState(1);
  const [difficulty, setDifficulty] = useState<BotDifficulty>("normal");

  const load = useCallback(async () => {
    if (token) {
      const r = await api.snapshot(token, gameId);
      if (r.ok) {
        setSnapshot(r.data);
        setState("ok");
        setAfter((a) => a ?? r.data.last_event_id ?? 0);
        if (r.data.game.status !== "lobby") navigate(`/game/${gameId}`);
        return;
      }
      if (r.status === 401) return dropSession(); // reloads as logged out
      if (r.status === 404) return setState("gone");
      if (r.status !== 403) return setError(r.error);
    }
    // Not a member, or not logged in: the game's public card.
    const c = await api.publicGame(gameId);
    if (c.ok) {
      setCard(c.data);
      setState("invite");
    } else if (c.status === 404) setState("gone");
    else setError(c.error);
  }, [token, gameId]);

  useEffect(() => {
    void load();
  }, [load]);

  // The latest `load`: a join that made a guest must reload with the guest's new session.
  const latestLoad = useRef(load);
  latestLoad.current = load;
  // Joins as the logged-in account, or as a new guest (stored like a login). Once it's in, the
  // snapshot loads and the lobby shows; a refusal (a cap, the game started) shows its message.
  const join = useCallback(async () => {
    triedJoin.current = true;
    setBusy(true);
    setError(null);
    const r = await joinAsGuest(gameId);
    setBusy(false);
    if (!r.ok) setError(r.error);
    await latestLoad.current();
  }, [gameId]);
  // Logged in and not in the game yet: the link joins at once (once).
  useEffect(() => {
    if (state === "invite" && token && card?.status === "lobby" && !triedJoin.current) void join();
  }, [state, token, card, join]);

  // Every lobby event (someone joined, the game started) refetches the snapshot.
  const onStop = (reason: StopReason) => {
    if (reason === "unauthorized") dropSession();
    else if (reason === "forbidden") void load();
    else setState("gone");
  };
  // The lobby was deleted (the host cancelled it, or nobody started it in time): back to the menu.
  // The host's own socket hears its cancel too: it gets "You cancelled", not "The host cancelled".
  const amHost = useRef(false);
  amHost.current = !!snapshot && snapshot.game.host_account_id === session?.account.id;
  const handlers = useMemo<EventHandlers>(
    () => ({
      lobby_closed: (payload) => {
        const { reason, message } = (payload ?? {}) as { reason?: unknown; message?: unknown };
        if (reason === "cancelled" && amHost.current) return onClosed(YOU_CANCELLED);
        onClosed(typeof message === "string" ? message : "The lobby was closed.");
      },
    }),
    [onClosed],
  );
  const live = useGameEvents({ gameId, token, after, handlers, refetch: () => void load(), onStop });
  useEffect(() => {
    if (live !== "down" || state !== "ok") return;
    const id = setInterval(() => void load(), POLL_MS);
    return () => clearInterval(id);
  }, [live, state, load]);

  const close = () => navigate("/");

  const act = async (call: (token: string) => Promise<{ ok: boolean; error?: string }>) => {
    if (!token) return;
    setBusy(true);
    const r = await call(token);
    setBusy(false);
    if (!r.ok) setError(r.error ?? "Something went wrong.");
    await load();
  };

  const cancelLobby = async () => {
    if (!token) return;
    setBusy(true);
    const r = await api.cancel(token, gameId);
    setBusy(false);
    setConfirmCancel(false);
    if (r.ok) onClosed(YOU_CANCELLED);
    else setError(r.error);
  };

  const logInFirst = () => {
    rememberInvite(gameId);
    onLogIn();
  };

  const game = snapshot?.game;
  const isHost = !!session && game?.host_account_id === session.account.id;
  const players = snapshot?.players ?? [];
  const enough = players.length >= MIN_PLAYERS;
  const room = MAX_BOTS - players.filter((p) => p.kind === "bot").length;
  const count = Math.min(botCount, Math.max(room, 1));

  return (
    <MenuPanel title="Lobby" onClose={close}>
      <div className="menu-form">
        {state === "loading" && (error ? <p className="menu-hint is-error" role="alert">{error}</p> : <p className="menu-note">Loading…</p>)}
        {state === "gone" && <p className="menu-note">This game doesn't exist any more.</p>}
        {state === "invite" && card && (
          <>
            {error && <p className="menu-hint is-error" role="alert">{error}</p>}
            <InviteCard card={card} loggedIn={!!session} busy={busy} onJoin={() => void join()} onLogIn={logInFirst} onBack={close} />
          </>
        )}
        {state === "ok" && game && (
          <>
            <p className="menu-note">
              {game.duration_minutes ? `${game.duration_minutes}-minute game` : "No time limit"} · {formatUSD(game.starting_balance)} each
            </p>
            <section className="menu-fieldset" aria-labelledby="lobby-players">
              <h3 id="lobby-players" className="menu-label">
                Players ({players.length})
              </h3>
              <ul className="lobby-players">
                {byName(players).map((p) => (
                  <li key={p.id} className="lobby-player">
                    <span className="other-player-avatar other-player-avatar-opponent" aria-hidden="true">
                      <AvatarContent player={toPlayer(p)} />
                    </span>
                    <span className="lobby-player-name">{p.name}</span>
                    {p.kind === "agent" && <AiBadge />}
                    {p.kind === "bot" && <BotBadge />}
                    {p.id === snapshot!.me && <span className="scoreboard-you">You</span>}
                    {p.account_id === game.host_account_id && (
                      <span className="lobby-host">
                        <Crown size={12} aria-hidden="true" /> Host
                      </span>
                    )}
                    {isHost && p.kind === "bot" && (
                      <button
                        type="button"
                        className="lobby-remove"
                        aria-label={`Remove ${p.name}`}
                        title={`Remove ${p.name}`}
                        disabled={busy}
                        onClick={() => void act((t) => api.removeBot(t, gameId, p.id))}
                      >
                        <X size={14} aria-hidden="true" />
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            </section>
            <InviteLink gameId={gameId} />
            {isHost && (
              <section className="menu-fieldset" aria-labelledby="lobby-bots">
                <h3 id="lobby-bots" className="menu-label">
                  Add bots
                </h3>
                <span className="menu-hint">Players the server runs by simple rules, no AI. Same rules as everyone; up to {MAX_BOTS} a game.</span>
                <div className="segmented" role="radiogroup" aria-label="How many bots">
                  {Array.from({ length: MAX_BOTS }, (_, i) => i + 1).map((n) => (
                    <label key={n} className="segmented-option">
                      <input type="radio" name="bot-count" checked={count === n} disabled={n > room} onChange={() => setBotCount(n)} className="visually-hidden" />
                      <span>{n}</span>
                    </label>
                  ))}
                </div>
                <div className="segmented" role="radiogroup" aria-label="Bot difficulty">
                  {BOT_DIFFICULTIES.map((d) => (
                    <label key={d} className="segmented-option">
                      <input type="radio" name="bot-difficulty" checked={difficulty === d} onChange={() => setDifficulty(d)} className="visually-hidden" />
                      <span>{d[0]!.toUpperCase() + d.slice(1)}</span>
                    </label>
                  ))}
                </div>
                <div className="lobby-bots-actions">
                  <button type="button" className="menu-btn" disabled={busy || room <= 0} onClick={() => void act((t) => api.addBots(t, gameId, count, difficulty))}>
                    <Cpu size={18} aria-hidden="true" /> {room <= 0 ? "Bots full" : `Add ${count} ${count === 1 ? "bot" : "bots"}`}
                  </button>
                </div>
              </section>
            )}
            <div className="menu-form-actions">
              {error && <span className="menu-hint is-error" role="alert">{error}</span>}
              {isHost ? (
                <>
                  {!enough && (
                    <span className="menu-hint" role="status">
                      Needs at least {MIN_PLAYERS} players to start (AI agents and bots count).
                    </span>
                  )}
                  <button type="button" className="menu-btn" disabled={busy} onClick={() => setConfirmCancel(true)}>
                    <XCircle size={18} aria-hidden="true" /> Cancel lobby
                  </button>
                  <button type="button" className="menu-btn menu-btn-primary menu-btn-start" disabled={busy || !enough} onClick={() => void act((t) => api.start(t, gameId))}>
                    <Play size={18} aria-hidden="true" /> {busy ? "Starting…" : "Start game"}
                  </button>
                </>
              ) : (
                <span className="menu-note" role="status">Waiting for the host to start…</span>
              )}
            </div>
          </>
        )}
      </div>
      <Modal isOpen={confirmCancel} onClose={() => setConfirmCancel(false)} className="modal-content-confirm">
        <div className="confirm">
          <h2 className="confirm-title">Cancel this lobby?</h2>
          <p className="confirm-text">The lobby is deleted and everyone in it goes back to the menu.</p>
          <div className="confirm-actions">
            {/* Keep gets focus so an accidental Enter doesn't cancel */}
            <button type="button" className="confirm-btn" onClick={() => setConfirmCancel(false)} autoFocus>
              Keep it
            </button>
            <button type="button" className="confirm-btn confirm-btn-danger" disabled={busy} onClick={() => void cancelLobby()}>
              <XCircle size={15} aria-hidden="true" /> Cancel lobby
            </button>
          </div>
        </div>
      </Modal>
    </MenuPanel>
  );
}
