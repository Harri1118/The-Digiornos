import { useCallback, useEffect, useRef, useState } from "react";
import { Bot, Globe, Info, LogIn, LogOut, Play, Settings, ShieldCheck, UserRound, X } from "lucide-react";
import { loadSettings, type UserSettings } from "@/game/setup";
import { useRoster } from "@/data/roster";
import { byName } from "@/lib/names";
import { gameIdIn, Link, navigate, usePathname } from "@/lib/navigation";
import { checkSession, logOut, useSession } from "@/online/session";
import { takeInvite } from "@/online/invite";
import { takeMenuNote } from "@/lib/menuNote";
import { AvatarContent, ProfileIconView } from "../playerAvatar";
import SettingsPanel from "./settingsPanel";
import DonateLink from "./donateLink";
import NewGamePanel from "./newGamePanel";
import AccountPanel from "./accountPanel";
import OnlineGamesPanel from "./onlineGamesPanel";
import LobbyPanel from "./lobbyPanel";
import PlayNowButton from "./playNowButton";

type Panel = "new-game" | "online" | "account" | "settings" | null;

// The menu screen (/): title, your online account, and the panels (New game, Online games, Account,
// Settings for dev games; /lobby/<id> shows an online game's lobby). The panels are part of the page,
// next to the title, not floating windows.
export default function Menu() {
  const session = useSession();
  const roster = useRoster();
  const path = usePathname();
  const lobbyId = gameIdIn(path, "lobby");
  const [settings, setSettings] = useState<UserSettings>(loadSettings);
  // `/#register` (the game-over note for guests): the Account panel, on its Register form.
  const [toRegister] = useState(() => window.location.hash === "#register");
  const [panel, setPanel] = useState<Panel>(toRegister ? "account" : null);
  // Why we're back here, if we were sent back (e.g. the online game was cleared from the server).
  const [note, setNote] = useState(takeMenuNote);
  const buttons = {
    "new-game": useRef<HTMLButtonElement>(null),
    online: useRef<HTMLButtonElement>(null),
    account: useRef<HTMLButtonElement>(null),
    settings: useRef<HTMLButtonElement>(null),
  };

  // A stored session may have expired since the last visit.
  useEffect(() => {
    void checkSession();
    if (window.location.hash) history.replaceState(null, "", window.location.pathname); // read above
  }, []);

  // Logged in after "Log in or register" on an invite link: back to that lobby, which joins it.
  const token = session?.token;
  useEffect(() => {
    if (!token) return;
    const invite = takeInvite();
    if (!invite) return;
    setPanel(null);
    navigate(`/lobby/${invite}`);
  }, [token]);

  // Closing a panel puts focus back on the button that opened it.
  const close = () => {
    if (panel) buttons[panel].current?.focus();
    setPanel(null);
  };
  const toggle = (next: Exclude<Panel, null>) => {
    if (lobbyId) navigate("/"); // leave the lobby view for the chosen panel
    setPanel((p) => (p === next && !lobbyId ? null : next));
  };
  // The lobby was cancelled or expired: back to the menu, saying why.
  const leaveLobby = useCallback((why: string) => {
    setNote(why);
    navigate("/");
  }, []);
  const openAccount = () => {
    if (lobbyId) navigate("/");
    setPanel("account");
  };
  const panelButton = (id: Exclude<Panel, null>, label: string, icon: React.ReactNode, primary = false) => (
    <button
      ref={buttons[id]}
      type="button"
      className={`menu-btn ${primary ? "menu-btn-primary" : ""}`}
      aria-expanded={panel === id && !lobbyId}
      aria-controls="menu-panel"
      onClick={() => toggle(id)}
    >
      {icon} {label}
    </button>
  );

  return (
    <main className="menu">
      <div className="menu-layout">
        <section className="menu-hero" aria-labelledby="menu-title">
          {note && (
            <p className="menu-note-banner" role="status">
              <Info size={16} aria-hidden="true" /> {note}
              <button type="button" className="icon-btn" onClick={() => setNote(null)} aria-label="Dismiss" title="Dismiss">
                <X size={14} aria-hidden="true" />
              </button>
            </p>
          )}
          <h1 id="menu-title" className="menu-title">The DiGiornos</h1>
          <p className="menu-tagline">Buy, renovate, burn and auction real properties against the family.</p>

          {/* Flavour: the bot characters you can play against */}
          <ul className="menu-cast" aria-label="Characters you can play against">
            {byName(roster).map((b) => (
              <li key={b.id} className="menu-cast-face" title={b.name} aria-label={b.name}>
                <AvatarContent player={b} />
              </li>
            ))}
          </ul>

          {/* Your online account (the identity in online games) */}
          <div className="menu-profile">
            <span className="menu-profile-avatar" aria-hidden="true">
              {session ? <ProfileIconView iconId={session.account.avatar ?? undefined} /> : <UserRound className="menu-profile-anon" />}
            </span>
            <span className="menu-profile-text">
              <span className="menu-profile-label">{session ? (session.account.guest ? "Playing as" : "Online as") : "Online games"}</span>
              <span className="menu-profile-name">{session ? session.account.username : "Not logged in"}</span>
            </span>
            {session ? (
              <button
                type="button"
                className="site-btn menu-profile-action"
                onClick={() => void logOut()}
                title={session.account.guest ? "A guest account can't log back in: logging out leaves it for good" : undefined}
              >
                <LogOut size={15} aria-hidden="true" /> Log out
              </button>
            ) : (
              <button type="button" className="site-btn menu-profile-action" onClick={openAccount}>
                <LogIn size={15} aria-hidden="true" /> Log in
              </button>
            )}
          </div>

          <div className="menu-actions">
            <PlayNowButton onError={setNote} />
            {panelButton("new-game", "New game", <Play size={18} aria-hidden="true" />)}
            {panelButton("online", "Online games", <Globe size={18} aria-hidden="true" />)}
            {panelButton("account", "Account", <UserRound size={18} aria-hidden="true" />)}
            {panelButton("settings", "Settings", <Settings size={18} aria-hidden="true" />)}
            <Link to="/agents" className="menu-btn">
              <Bot size={18} aria-hidden="true" /> Connect your AI
            </Link>
            {/* Only for admins (GET /me's is_admin): the MCP switch and the characters */}
            {session?.account.is_admin && (
              <Link to="/admin" className="menu-btn">
                <ShieldCheck size={18} aria-hidden="true" /> Admin
              </Link>
            )}
          </div>

          {/* Who you are in dev games (Settings) */}
          <p className="menu-dev-identity">
            <span className="menu-dev-identity-icon" aria-hidden="true">
              <ProfileIconView iconId={settings.iconId} />
            </span>
            Dev games: playing as {settings.name}
          </p>

          <DonateLink />
        </section>

        {lobbyId ? (
          <LobbyPanel key={lobbyId} gameId={lobbyId} onLogIn={openAccount} onClosed={leaveLobby} />
        ) : (
          <>
            {panel === "new-game" && <NewGamePanel onClose={close} onLogIn={() => setPanel("account")} />}
            {panel === "online" && <OnlineGamesPanel onClose={close} />}
            {panel === "account" && <AccountPanel onClose={close} register={toRegister} />}
            {panel === "settings" && <SettingsPanel settings={settings} onSaved={setSettings} onClose={close} />}
          </>
        )}
      </div>
    </main>
  );
}
