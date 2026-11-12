import { useState, type SubmitEvent } from "react";
import { Bot, FlaskConical, Globe, LogIn, Play } from "lucide-react";
import { useRoster } from "@/data/roster";
import { byName } from "@/lib/names";
import { AvatarContent } from "../playerAvatar";
import { GAME_LENGTHS, loadSetup, saveSetup, resetClock, STARTING_BALANCES, type GameSetup } from "@/game/setup";
import { navigate } from "@/lib/navigation";
import { api } from "@/online/api";
import { useSession } from "@/online/session";
import MenuPanel from "./menuPanel";

const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

type Mode = "normal" | "dev";

// New game: Normal (online, on the game server: a lobby others join, timed, or "No limit (dev)" for
// testing with agents) or Dev (this screen only: you + simulated bot characters, no time limit, for
// testing). Normal is the default.
export default function NewGamePanel({ onClose, onLogIn }: { onClose: () => void; onLogIn: () => void }) {
  const [mode, setMode] = useState<Mode>("normal");

  return (
    <MenuPanel title="New game" onClose={onClose}>
      {/* Two tabs; Dev is set apart (dashed amber) so it isn't picked by accident */}
      <div className="mode-switch" role="radiogroup" aria-label="Game mode">
        <label className="mode-option">
          <input type="radio" name="game-mode" checked={mode === "normal"} onChange={() => setMode("normal")} className="visually-hidden" />
          <span>
            <Globe size={15} aria-hidden="true" /> Normal <span className="mode-option-note">online</span>
          </span>
        </label>
        <label className="mode-option mode-option-dev">
          <input type="radio" name="game-mode" checked={mode === "dev"} onChange={() => setMode("dev")} className="visually-hidden" />
          <span>
            <FlaskConical size={15} aria-hidden="true" /> DEV <span className="mode-option-note">this screen, no limit</span>
          </span>
        </label>
      </div>
      {mode === "normal" ? <NormalGameForm onLogIn={onLogIn} /> : <DevGameForm />}
    </MenuPanel>
  );
}

function BalanceChoice({ name, value, onChange }: { name: string; value: number; onChange: (amount: number) => void }) {
  return (
    <fieldset className="menu-fieldset">
      <legend className="menu-label">Starting balance (everyone)</legend>
      <div className="segmented">
        {STARTING_BALANCES.map((amount) => (
          <label key={amount} className="segmented-option">
            <input type="radio" name={name} checked={value === amount} onChange={() => onChange(amount)} className="visually-hidden" />
            <span>{formatUSD(amount)}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

// Normal: creates a game on the server (you host it and join it), then opens its lobby.
// minutes null = "No limit (dev)": an online dev game (`dev: true`, no time limit), where agents
// joining over MCP just follow their operator (UI testing).
function NormalGameForm({ onLogIn }: { onLogIn: () => void }) {
  const session = useSession();
  const [minutes, setMinutes] = useState<number | null>(GAME_LENGTHS[0]);
  const [balance, setBalance] = useState(100_000);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!session) {
    return (
      <div className="menu-form">
        <p className="menu-note">Online games need an account: log in or register (name, password and profile icon).</p>
        <div className="menu-form-actions">
          <button type="button" className="menu-btn menu-btn-primary" onClick={onLogIn}>
            <LogIn size={18} aria-hidden="true" /> Log in or register
          </button>
        </div>
      </div>
    );
  }

  const handleSubmit = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    const length = minutes === null ? { dev: true } : { duration_minutes: minutes };
    const created = await api.createGame(session.token, { ...length, starting_balance: balance });
    if (!created.ok) {
      setBusy(false);
      return setError(created.error);
    }
    // The host plays too, so they join their own game like everyone else.
    const joined = await api.join(session.token, created.data.id);
    setBusy(false);
    if (!joined.ok) return setError(joined.error);
    navigate(`/lobby/${created.data.id}`);
  };

  return (
    <form className="menu-form" onSubmit={handleSubmit}>
      <p className="menu-note">
        <Bot size={15} aria-hidden="true" /> Opponents are the players who join your lobby. AI bots will join online games later.
      </p>
      <fieldset className="menu-fieldset">
        <legend className="menu-label">Game length</legend>
        <div className="segmented">
          {GAME_LENGTHS.map((m) => (
            <label key={m} className="segmented-option">
              <input type="radio" name="game-length" checked={minutes === m} onChange={() => setMinutes(m)} className="visually-hidden" />
              <span>{m} min</span>
            </label>
          ))}
          <label className="segmented-option">
            <input type="radio" name="game-length" checked={minutes === null} onChange={() => setMinutes(null)} className="visually-hidden" />
            <span>No limit (dev)</span>
          </label>
        </div>
        {minutes === null && (
          <span className="menu-hint">For testing: agents who join just do what you tell them, out of character.</span>
        )}
      </fieldset>
      <BalanceChoice name="online-balance" value={balance} onChange={setBalance} />
      <div className="menu-form-actions">
        {error && <span className="menu-hint is-error" role="alert">{error}</span>}
        <button type="submit" className="menu-btn menu-btn-primary menu-btn-start" disabled={busy}>
          <Globe size={18} aria-hidden="true" /> {busy ? "Creating…" : "Create game"}
        </button>
      </div>
    </form>
  );
}

// Dev: the local game (who plays, starting cash), saved so a reload of /game keeps it.
// Starts from the last setup used.
function DevGameForm() {
  const roster = useRoster();
  const [setup, setSetup] = useState<GameSetup>(loadSetup);
  const none = setup.botIds.length === 0;

  const toggleBot = (id: string) =>
    setSetup((s) => ({
      ...s,
      // Keep roster order whatever order they're ticked in.
      botIds: s.botIds.includes(id) ? s.botIds.filter((b) => b !== id) : roster.map((b) => b.id).filter((b) => b === id || s.botIds.includes(b)),
    }));

  const handleSubmit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (none) return;
    saveSetup(setup);
    // A new game: it opens Offline on /game, waiting for Play (the stored clock keeps it across reloads).
    resetClock();
    navigate("/game");
  };

  return (
    <form className="menu-form" onSubmit={handleSubmit}>
      <p className="menu-note">Runs on this screen only, with simulated bots and no time limit: it ends when you flip. For testing.</p>
      <fieldset className="menu-fieldset">
        <legend className="menu-label">Opponents</legend>
        <p className="menu-note">
          <Bot size={15} aria-hidden="true" /> Every opponent is a bot: an AI agent playing this character.
        </p>
        <div className="bot-picker">
          {byName(roster).map((b) => (
            <label key={b.id} className="bot-option">
              <input
                type="checkbox"
                checked={setup.botIds.includes(b.id)}
                onChange={() => toggleBot(b.id)}
                className="visually-hidden"
              />
              <span className="bot-option-photo">
                <AvatarContent player={b} />
              </span>
              <span className="bot-option-name">{b.name}</span>
              <span className="bot-option-badge" aria-hidden="true">
                <Bot size={12} /> AI
              </span>
            </label>
          ))}
        </div>
        <span className={`menu-hint ${none ? "is-error" : ""}`} role="status">
          {none ? "Pick at least one opponent." : `${setup.botIds.length} of ${roster.length} playing`}
        </span>
      </fieldset>

      <BalanceChoice name="dev-balance" value={setup.startingBalance} onChange={(amount) => setSetup((s) => ({ ...s, startingBalance: amount }))} />

      <div className="menu-form-actions">
        <button type="submit" className="menu-btn menu-btn-primary menu-btn-start" disabled={none}>
          <Play size={18} aria-hidden="true" /> Start dev game
        </button>
      </div>
    </form>
  );
}
