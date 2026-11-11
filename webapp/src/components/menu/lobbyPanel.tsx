import { useCallback, useEffect, useState } from "react";
import { Crown, LogIn, Play } from "lucide-react";
import { navigate } from "@/lib/navigation";
import { byName } from "@/lib/names";
import { api, type Snapshot } from "@/online/api";
import { toPlayer } from "@/online/mapping";
import { dropSession, useSession } from "@/online/session";
import { AvatarContent } from "../playerAvatar";
import MenuPanel from "./menuPanel";

const POLL_MS = 2000;
const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// An online game's lobby (/lobby/<id>): who has joined, polled every couple of seconds. The host
// starts the game; everyone moves to /game/<id> as soon as it has started.
export default function LobbyPanel({ gameId, onLogIn }: { gameId: string; onLogIn: () => void }) {
  const session = useSession();
  const token = session?.token ?? null;
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  // "not-member": a link to someone's lobby; offer to join. "gone": no such game.
  const [state, setState] = useState<"loading" | "ok" | "not-member" | "gone">("loading");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    if (!token) return;
    const r = await api.snapshot(token, gameId);
    if (r.ok) {
      setSnapshot(r.data);
      setState("ok");
      if (r.data.game.status !== "lobby") navigate(`/game/${gameId}`);
    } else if (r.status === 401) dropSession();
    else if (r.status === 403) setState("not-member");
    else if (r.status === 404) setState("gone");
    else setError(r.error);
  }, [token, gameId]);

  useEffect(() => {
    void load();
    const id = setInterval(() => void load(), POLL_MS);
    return () => clearInterval(id);
  }, [load]);

  const close = () => navigate("/");

  const act = async (call: (token: string) => Promise<{ ok: boolean; error?: string }>) => {
    if (!token) return;
    setBusy(true);
    const r = await call(token);
    setBusy(false);
    if (!r.ok) setError(r.error ?? "Something went wrong.");
    await load();
  };

  if (!session) {
    return (
      <MenuPanel title="Lobby" onClose={close}>
        <div className="menu-form">
          <p className="menu-note">Log in to join this game.</p>
          <div className="menu-form-actions">
            <button type="button" className="menu-btn menu-btn-primary" onClick={onLogIn}>
              <LogIn size={18} aria-hidden="true" /> Log in or register
            </button>
          </div>
        </div>
      </MenuPanel>
    );
  }

  const game = snapshot?.game;
  const isHost = game?.host_account_id === session.account.id;
  const players = snapshot?.players ?? [];

  return (
    <MenuPanel title="Lobby" onClose={close}>
      <div className="menu-form">
        {state === "loading" && <p className="menu-note">Loading…</p>}
        {state === "gone" && <p className="menu-note">This game doesn't exist any more.</p>}
        {state === "not-member" && (
          <>
            <p className="menu-note">You're not in this game yet.</p>
            <div className="menu-form-actions">
              <button type="button" className="menu-btn menu-btn-primary" disabled={busy} onClick={() => void act((t) => api.join(t, gameId))}>
                {busy ? "Joining…" : "Join this game"}
              </button>
            </div>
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
                    {p.id === snapshot!.me && <span className="scoreboard-you">You</span>}
                    {p.account_id === game.host_account_id && (
                      <span className="lobby-host">
                        <Crown size={12} aria-hidden="true" /> Host
                      </span>
                    )}
                  </li>
                ))}
              </ul>
            </section>
            <div className="menu-form-actions">
              {error && <span className="menu-hint is-error" role="alert">{error}</span>}
              {isHost ? (
                <button type="button" className="menu-btn menu-btn-primary menu-btn-start" disabled={busy} onClick={() => void act((t) => api.start(t, gameId))}>
                  <Play size={18} aria-hidden="true" /> {busy ? "Starting…" : "Start game"}
                </button>
              ) : (
                <span className="menu-note" role="status">Waiting for the host to start…</span>
              )}
            </div>
          </>
        )}
      </div>
    </MenuPanel>
  );
}
