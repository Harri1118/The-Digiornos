import { useCallback, useEffect, useState } from "react";
import { LogIn, RefreshCw } from "lucide-react";
import { navigate } from "@/lib/navigation";
import { api, isRunning, type GameSummary } from "@/online/api";
import { dropSession, useSession } from "@/online/session";
import MenuPanel from "./menuPanel";

const REFRESH_MS = 5000;
const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const STATUS_LABEL: Record<GameSummary["status"], string> = { lobby: "Lobby", in_progress: "In progress", active: "In progress", ended: "Ended" };

// Online games: your games (open their lobby, or rejoin a running one) and open lobbies to join.
// Refreshed every few seconds while open.
export default function OnlineGamesPanel({ onClose, onLogIn }: { onClose: () => void; onLogIn: () => void }) {
  const session = useSession();
  const token = session?.token ?? null;
  const [games, setGames] = useState<GameSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [joining, setJoining] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!token) return;
    const r = await api.listGames(token);
    if (r.ok) {
      setGames(r.data);
      setError(null);
    } else if (r.status === 401) dropSession();
    else setError(r.error);
  }, [token]);

  useEffect(() => {
    void load();
    const id = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(id);
  }, [load]);

  const join = async (id: string) => {
    if (!token) return;
    setJoining(id);
    const r = await api.join(token, id);
    setJoining(null);
    if (r.ok) navigate(`/lobby/${id}`);
    else setError(r.error);
  };

  if (!session) {
    return (
      <MenuPanel title="Online games" onClose={onClose}>
        <div className="menu-form">
          <p className="menu-note">Log in to see and join online games.</p>
          <div className="menu-form-actions">
            <button type="button" className="menu-btn menu-btn-primary" onClick={onLogIn}>
              <LogIn size={18} aria-hidden="true" /> Log in or register
            </button>
          </div>
        </div>
      </MenuPanel>
    );
  }

  const mine = games?.filter((g) => g.joined) ?? [];
  const open = games?.filter((g) => !g.joined && g.status === "lobby") ?? [];

  const row = (g: GameSummary) => (
    <li key={g.id} className="game-row">
      <span className="game-row-text">
        <span className="game-row-title">
          {g.host_account_id === session.account.id ? "Your game" : "Game"} · {g.players} {g.players === 1 ? "player" : "players"}
          <span className={`game-row-status is-${isRunning(g.status) ? "running" : g.status}`}>{STATUS_LABEL[g.status]}</span>
        </span>
        <span className="game-row-meta">
          {g.duration_minutes ? `${g.duration_minutes} min` : "No time limit"} · {formatUSD(g.starting_balance)} each
        </span>
      </span>
      {g.joined ? (
        g.status === "lobby" ? (
          <button type="button" className="menu-btn" onClick={() => navigate(`/lobby/${g.id}`)}>Open lobby</button>
        ) : isRunning(g.status) ? (
          <button type="button" className="menu-btn menu-btn-primary" onClick={() => navigate(`/game/${g.id}`)}>Rejoin</button>
        ) : null
      ) : (
        <button type="button" className="menu-btn menu-btn-primary" disabled={joining !== null} onClick={() => void join(g.id)}>
          {joining === g.id ? "Joining…" : "Join"}
        </button>
      )}
    </li>
  );

  return (
    <MenuPanel title="Online games" onClose={onClose}>
      <div className="menu-form">
        {error && <p className="menu-hint is-error" role="alert">{error}</p>}
        {games === null && !error && <p className="menu-note">Loading…</p>}
        {games !== null && (
          <>
            <section className="menu-fieldset" aria-labelledby="my-games">
              <h3 id="my-games" className="menu-label">Your games</h3>
              {mine.length ? <ul className="game-list">{mine.map(row)}</ul> : <p className="menu-note">None yet: create one in New game.</p>}
            </section>
            <section className="menu-fieldset" aria-labelledby="open-games">
              <h3 id="open-games" className="menu-label">Open lobbies</h3>
              {open.length ? <ul className="game-list">{open.map(row)}</ul> : <p className="menu-note">No open lobbies right now.</p>}
            </section>
          </>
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
