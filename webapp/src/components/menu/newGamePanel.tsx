import { useState, type SubmitEvent } from "react";
import { Bot, FlaskConical, Play } from "lucide-react";
import { PLAYER_AVATARS } from "@/data/playerAvatars";
import { BOTS, GAME_LENGTHS, loadSetup, saveSetup, startClock, STARTING_BALANCES, type GameSetup } from "@/game/setup";
import { navigate } from "@/lib/navigation";
import MenuPanel from "./menuPanel";

const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// Sets up the local game (who plays, starting cash), saves it so a reload of /game keeps it, and starts it.
// Starts from the last setup used.
export default function NewGamePanel({ onClose }: { onClose: () => void }) {
  const [setup, setSetup] = useState<GameSetup>(loadSetup);
  const none = setup.botIds.length === 0;

  const toggleBot = (id: string) =>
    setSetup((s) => ({
      ...s,
      // Keep roster order whatever order they're ticked in.
      botIds: s.botIds.includes(id) ? s.botIds.filter((b) => b !== id) : BOTS.map((b) => b.id).filter((b) => b === id || s.botIds.includes(b)),
    }));

  const handleSubmit = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (none) return;
    saveSetup(setup);
    // A new game: fresh clock (the stored one is what keeps a reload of /game counting down).
    startClock(setup);
    navigate("/game");
  };

  return (
    <MenuPanel title="New game" onClose={onClose}>
      <form className="menu-form" onSubmit={handleSubmit}>
        <fieldset className="menu-fieldset">
          <legend className="menu-label">Opponents</legend>
          <p className="menu-note">
            <Bot size={15} aria-hidden="true" /> Every opponent is a bot: an AI agent playing this character.
          </p>
          <div className="bot-picker">
            {BOTS.map((b) => (
              <label key={b.id} className="bot-option">
                <input
                  type="checkbox"
                  checked={setup.botIds.includes(b.id)}
                  onChange={() => toggleBot(b.id)}
                  className="visually-hidden"
                />
                <img className="bot-option-photo" src={PLAYER_AVATARS[b.id]} alt="" />
                <span className="bot-option-name">{b.name}</span>
                <span className="bot-option-badge" aria-hidden="true">
                  <Bot size={12} /> AI
                </span>
              </label>
            ))}
          </div>
          <span className={`menu-hint ${none ? "is-error" : ""}`} role="status">
            {none ? "Pick at least one opponent." : `${setup.botIds.length} of ${BOTS.length} playing`}
          </span>
        </fieldset>

        <fieldset className="menu-fieldset">
          <legend className="menu-label">Starting balance (everyone)</legend>
          <div className="segmented">
            {STARTING_BALANCES.map((amount) => (
              <label key={amount} className="segmented-option">
                <input
                  type="radio"
                  name="starting-balance"
                  checked={setup.startingBalance === amount}
                  onChange={() => setSetup((s) => ({ ...s, startingBalance: amount }))}
                  className="visually-hidden"
                />
                <span>{formatUSD(amount)}</span>
              </label>
            ))}
          </div>
        </fieldset>

        <fieldset className="menu-fieldset">
          <legend className="menu-label">Game length</legend>
          <div className="length-choices">
            <div className="segmented">
              {GAME_LENGTHS.map((minutes) => (
                <label key={minutes} className="segmented-option">
                  <input
                    type="radio"
                    name="game-length"
                    checked={!setup.dev && setup.durationMinutes === minutes}
                    onChange={() => setSetup((s) => ({ ...s, durationMinutes: minutes, dev: false }))}
                    className="visually-hidden"
                  />
                  <span>{minutes} min</span>
                </label>
              ))}
            </div>
            {/* Set apart (dashed, amber) so it's never picked by accident: a test game with no time limit */}
            <label className="dev-option" title="No time limit: the game only ends when you flip. For testing.">
              <input
                type="radio"
                name="game-length"
                checked={setup.dev}
                onChange={() => setSetup((s) => ({ ...s, durationMinutes: null, dev: true }))}
                className="visually-hidden"
              />
              <span>
                <FlaskConical size={14} aria-hidden="true" /> DEV <span className="dev-option-note">no limit</span>
              </span>
            </label>
          </div>
          {setup.dev && <span className="menu-hint">Dev game: no countdown, it only ends when you flip.</span>}
        </fieldset>

        <div className="menu-form-actions">
          <button type="submit" className="menu-btn menu-btn-primary menu-btn-start" disabled={none}>
            <Play size={18} aria-hidden="true" /> Start game
          </button>
        </div>
      </form>
    </MenuPanel>
  );
}
