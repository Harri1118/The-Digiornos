import { useCallback, useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";
import { navigate } from "@/lib/navigation";
import { api, isRunning, type GameSummary, type PublicGame } from "@/online/api";
import { gameLength, lobbyAge, lobbyCount } from "@/online/invite";
import { dropSession, useSession } from "@/online/session";
import MenuPanel from "./menuPanel";

const REFRESH_MS = 10_000;
const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const STATUS_LABEL: Record<GameSummary["status"], string> = { lobby: "Lobby", in_progress: "In progress", active: "In progress", ended: "Ended" };

// Online games: open lobbies anyone can join (the public list, no login needed) and, logged in, your
// own games (open their lobby, or rejoin a running one). Refreshed every 10 s while open.
// Join, logged out: the lobby's invite card (play as guest, or log in first).
export default function OnlineGamesPanel({ onClose }: { onClose: () => void }) {
  const session = useSession();
  const token = session?.token ?? null;
  const [lobbies, setLobbies] = useState<PublicGame[] | null>(null);
  const [mine, setMine] = useState<GameSummary[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [joining, setJoining] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now);

  const load = useCallback(async () => {
    const [open, own] = await Promise.all([api.publicLobbies(), token ? api.listGames(token) : null]);
    setNow(Date.now());
    if (own && !own.ok && own.status === 401) dropSession();
    setMine(own?.ok ? own.data.filter((g) => g.joined) : []);
    if (open.ok) setLobbies(open.data);
    const failed = !open.ok ? open : own && !own.ok && own.status !== 401 ? own : null;
    setError(failed ? failed.error : null);
  }, [token]);

  useEffect(() => {
    void load();
    const id = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(id);
  }, [load]);

  const join = async (id: string) => {
    if (!token) return navigate(`/lobby/${id}`);
    setJoining(id);
    const r = await api.join(token, id);
    setJoining(null);
    if (r.ok) navigate(`/lobby/${id}`);
    else setError(r.error);
  };

  const mineIds = new Set(mine.map((g) => g.id));
  const open = lobbies?.filter((g) => !mineIds.has(g.id)) ?? [];

  const myRow = (g: GameSummary) => (
    <li key={g.id} className="game-row">
      <span className="game-row-text">
        <span className="game-row-title">
          {g.host_account_id === session?.account.id ? "Your game" : "Game"} · {g.players} {g.players === 1 ? "player" : "players"}
          <span className={`game-row-status is-${isRunning(g.status) ? "running" : g.status}`}>{STATUS_LABEL[g.status]}</span>
        </span>
        <span className="game-row-meta">
          {gameLength(g.duration_minutes)} · {formatUSD(g.starting_balance)} each
        </span>
      </span>
      {g.status === "lobby" ? (
        <button type="button" className="menu-btn" onClick={() => navigate(`/lobby/${g.id}`)}>Open lobby</button>
      ) : isRunning(g.status) ? (
        <button type="button" className="menu-btn menu-btn-primary" onClick={() => navigate(`/game/${g.id}`)}>Rejoin</button>
      ) : null}
    </li>
  );

  const openRow = (g: PublicGame) => (
    <li key={g.id} className="game-row">
      <span className="game-row-text">
        <span className="game-row-title">
          {g.host_name}'s game
          <span className="game-row-status is-lobby">{lobbyCount(g)}</span>
        </span>
        <span className="game-row-meta">
          {gameLength(g.duration_minutes)} · {formatUSD(g.starting_balance)} each · opened {lobbyAge(g.created_at, now)}
        </span>
      </span>
      <button type="button" className="menu-btn menu-btn-primary" disabled={joining !== null} onClick={() => void join(g.id)}>
        {joining === g.id ? "Joining…" : "Join"}
      </button>
    </li>
  );

  return (
    <MenuPanel title="Online games" onClose={onClose}>
      <div className="menu-form">
        {error && <p className="menu-hint is-error" role="alert">{error}</p>}
        {lobbies === null && !error && <p className="menu-note">Loading…</p>}
        {session && mine.length > 0 && (
          <section className="menu-fieldset" aria-labelledby="my-games">
            <h3 id="my-games" className="menu-label">Your games</h3>
            <ul className="game-list">{mine.map(myRow)}</ul>
          </section>
        )}
        {lobbies !== null && (
          <section className="menu-fieldset" aria-labelledby="open-games">
            <h3 id="open-games" className="menu-label">Open lobbies</h3>
            {open.length ? (
              <ul className="game-list">{open.map(openRow)}</ul>
            ) : (
              <p className="menu-note">No open lobbies right now: start one in New game, or Play now against bots.</p>
            )}
            {!session && <span className="menu-hint">No account needed: join as a guest, or log in first.</span>}
          </section>
        )}
        <div className="menu-form-actions">
          <button type="button" className="menu-btn" onClick={() => void load()}>
            <RefreshCw size={16} aria-hidden="true" /> Refresh
          </button>
        </div>
      </div>
    </MenuPanel>
  );
}
