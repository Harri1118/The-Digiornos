import { ArrowLeft, LogIn, UserPlus, Zap } from "lucide-react";
import type { PublicGame } from "@/online/api";
import { gameLength, lobbyCount } from "@/online/invite";

const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

type Props = {
  card: PublicGame;
  // Logged in: one Join button (also tried once on arrival). Logged out: guest or log in.
  loggedIn: boolean;
  busy: boolean;
  onJoin: () => void;
  onLogIn: () => void;
  onBack: () => void;
};

// What a lobby link (/lobby/<id>) shows someone who isn't in the game: the game's public card,
// then a way in. A game that has started (or ended) can't be joined, and there's no spectating.
export default function InviteCard({ card, loggedIn, busy, onJoin, onLogIn, onBack }: Props) {
  if (card.status !== "lobby") {
    return (
      <>
        <p className="menu-note">{card.status === "ended" ? "This game is over." : "This game already started."} Games can only be joined in the lobby.</p>
        <div className="menu-form-actions">
          <button type="button" className="menu-btn menu-btn-primary" onClick={onBack}>
            <ArrowLeft size={18} aria-hidden="true" /> Back to the menu
          </button>
        </div>
      </>
    );
  }
  return (
    <>
      <p className="menu-note">
        <strong>{card.host_name}</strong> invites you to a game.
      </p>
      <p className="menu-hint">
        {lobbyCount(card)} · {gameLength(card.duration_minutes)} · {formatUSD(card.starting_balance)} each
      </p>
      <div className="menu-form-actions">
        {loggedIn ? (
          <button type="button" className="menu-btn menu-btn-primary" disabled={busy} onClick={onJoin}>
            <UserPlus size={18} aria-hidden="true" /> {busy ? "Joining…" : "Join this game"}
          </button>
        ) : (
          <>
            <button type="button" className="menu-btn" disabled={busy} onClick={onLogIn}>
              <LogIn size={18} aria-hidden="true" /> Log in or register
            </button>
            <button type="button" className="menu-btn menu-btn-primary" disabled={busy} onClick={onJoin}>
              <Zap size={18} aria-hidden="true" /> {busy ? "Joining…" : "Play as guest"}
            </button>
          </>
        )}
      </div>
      {!loggedIn && <p className="menu-hint">No signup: a guest plays one game at a time and can register later.</p>}
    </>
  );
}
