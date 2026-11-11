import { useRef, useState } from "react";
import { Play, Settings } from "lucide-react";
import { BOTS, loadSettings, type UserSettings } from "@/game/setup";
import { PLAYER_AVATARS } from "@/data/playerAvatars";
import { ProfileIconView } from "../playerAvatar";
import SettingsPanel from "./settingsPanel";
import NewGamePanel from "./newGamePanel";

type Panel = "new-game" | "settings" | null;

// The menu screen (/): title, who you are, and the two panels (New game, Settings). The panels are
// part of the page, next to the title, not floating windows.
export default function Menu() {
  const [settings, setSettings] = useState<UserSettings>(loadSettings);
  const [panel, setPanel] = useState<Panel>(null);
  const newGameBtn = useRef<HTMLButtonElement>(null);
  const settingsBtn = useRef<HTMLButtonElement>(null);

  // Closing a panel puts focus back on the button that opened it.
  const close = () => {
    (panel === "settings" ? settingsBtn : newGameBtn).current?.focus();
    setPanel(null);
  };
  const toggle = (next: Exclude<Panel, null>) => setPanel((p) => (p === next ? null : next));

  return (
    <main className="menu">
      <div className="menu-layout">
        <section className="menu-hero" aria-labelledby="menu-title">
          <h1 id="menu-title" className="menu-title">The DiGiornos</h1>
          <p className="menu-tagline">Buy, renovate, burn and auction real properties against the family.</p>

          {/* Flavour: the bot characters you can play against */}
          <ul className="menu-cast" aria-label="Characters you can play against">
            {BOTS.map((b) => (
              <li key={b.id} className="menu-cast-face" title={b.name}>
                <img src={PLAYER_AVATARS[b.id]} alt={b.name} />
              </li>
            ))}
          </ul>

          <div className="menu-profile">
            <span className="menu-profile-avatar" aria-hidden="true">
              <ProfileIconView iconId={settings.iconId} />
            </span>
            <span className="menu-profile-text">
              <span className="menu-profile-label">Playing as</span>
              <span className="menu-profile-name">{settings.name}</span>
            </span>
          </div>

          <div className="menu-actions">
            <button
              ref={newGameBtn}
              type="button"
              className="menu-btn menu-btn-primary"
              aria-expanded={panel === "new-game"}
              aria-controls="menu-panel"
              onClick={() => toggle("new-game")}
            >
              <Play size={18} aria-hidden="true" /> New game
            </button>
            <button
              ref={settingsBtn}
              type="button"
              className="menu-btn"
              aria-expanded={panel === "settings"}
              aria-controls="menu-panel"
              onClick={() => toggle("settings")}
            >
              <Settings size={18} aria-hidden="true" /> Settings
            </button>
          </div>
        </section>

        {panel === "new-game" && <NewGamePanel onClose={close} />}
        {panel === "settings" && (
          <SettingsPanel
            settings={settings}
            onSaved={setSettings}
            onClose={close}
          />
        )}
      </div>
    </main>
  );
}
