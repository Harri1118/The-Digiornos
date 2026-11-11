import { useCallback, useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { ArrowLeft, Pencil, Plus, ShieldAlert } from "lucide-react";
import { Link } from "@/lib/navigation";
import { checkSession, useSession } from "@/online/session";
import { loadRoster } from "@/data/roster";
import { profilePicture } from "@/data/pictures";
import { compareNames } from "@/lib/names";
import { initialsOf } from "@/components/playerAvatar";
import { adminApi, type AdminProfile } from "./api";
import ProfileWindow from "./profileWindow";

// /admin: the MCP switch and the characters (create / edit / retire, pictures, relationships). Only for
// accounts the server lists in ADMIN_USERNAMES (GET /me's is_admin); everyone else gets a note. The
// server checks every call again (403 "Admins only.").
export default function AdminPage() {
  const session = useSession();
  const [checked, setChecked] = useState(false);

  // is_admin comes from GET /me: refresh the stored account before deciding.
  useEffect(() => {
    void checkSession().finally(() => setChecked(true));
  }, []);

  let body;
  if (!checked) body = <p className="menu-note">Checking your account…</p>;
  else if (!session) body = <Note>Log in on the menu with an admin account to use this page.</Note>;
  else if (!session.account.is_admin) body = <Note>Admins only. {session.account.username} isn't an admin on this server.</Note>;
  else
    body = (
      <>
        <McpSection token={session.token} />
        <ProfilesSection token={session.token} />
      </>
    );

  return (
    <main className="menu admin">
      <div className="admin-layout">
        <header className="admin-header">
          <Link to="/" className="site-btn">
            <ArrowLeft size={15} aria-hidden="true" /> Menu
          </Link>
          <h1 className="admin-title">Admin</h1>
        </header>
        {body}
      </div>
    </main>
  );
}

function Note({ children }: { children: React.ReactNode }) {
  return (
    <p className="menu-note-banner admin-denied" role="alert">
      <ShieldAlert size={16} aria-hidden="true" /> {children}
    </p>
  );
}

// The global MCP switch (tasks/contracts/realtime.md §5): off by default; when off, /mcp refuses agents.
function McpSection({ token }: { token: string }) {
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void adminApi.mcp(token).then((r) => (r.ok ? setEnabled(r.data.enabled) : setError(r.error)));
  }, [token]);

  const toggle = async (next: boolean) => {
    setBusy(true);
    setError(null);
    const r = await adminApi.setMcp(token, next);
    setBusy(false);
    if (r.ok) setEnabled(r.data.enabled);
    else setError(r.error);
  };

  return (
    <section className="menu-panel admin-section" aria-labelledby="admin-mcp">
      <h2 id="admin-mcp" className="menu-panel-title">AI agents</h2>
      <label className="admin-switch">
        <input
          type="checkbox"
          role="switch"
          checked={!!enabled}
          disabled={enabled === null || busy}
          onChange={(e) => void toggle(e.target.checked)}
        />
        <span className="admin-switch-track" aria-hidden="true" />
        Allow AI agents (MCP)
      </label>
      <p className="menu-note">
        {enabled === null && !error
          ? "Loading…"
          : enabled
            ? "On: agents can connect to /mcp and play."
            : "Off (the default): /mcp refuses every agent with \"AI agents are turned off on this server.\""}
      </p>
      {error && <p className="menu-hint is-error" role="alert">{error}</p>}
    </section>
  );
}

// The characters, alphabetically (retired ones too, marked), each opening its own editor window.
function ProfilesSection({ token }: { token: string }) {
  const [profiles, setProfiles] = useState<AdminProfile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Open editor windows, back to front: a profile id, or "new-<n>" for a character not created yet.
  const [windows, setWindows] = useState<{ key: string; id: string | null; slot: number }[]>([]);
  const [nextNew, setNextNew] = useState(0);

  const reload = useCallback(async () => {
    const r = await adminApi.profiles(token);
    if (r.ok) setProfiles([...r.data].sort((a, b) => compareNames(a.display_name, b.display_name)));
    else setError(r.error);
  }, [token]);

  useEffect(() => void reload(), [reload]);

  const slot = () => windows.length % 6;
  const open = (id: string) =>
    setWindows((ws) => (ws.some((w) => w.id === id) ? front(ws, ws.find((w) => w.id === id)!.key) : [...ws, { key: id, id, slot: slot() }]));
  const openNew = () => {
    setWindows((ws) => [...ws, { key: `new-${nextNew}`, id: null, slot: slot() }]);
    setNextNew((n) => n + 1);
  };
  const front = <T extends { key: string }>(ws: T[], key: string) => [...ws.filter((w) => w.key !== key), ...ws.filter((w) => w.key === key)];
  const onSaved = (saved: AdminProfile, key: string) => {
    setWindows((ws) => ws.map((w) => (w.key === key ? { ...w, id: saved.id } : w)));
    setProfiles((ps) =>
      [...(ps ?? []).filter((p) => p.id !== saved.id), saved].sort((a, b) => compareNames(a.display_name, b.display_name)),
    );
    void loadRoster(true); // the menu's faces and the Dev picker pick the change up
  };

  return (
    <section className="menu-panel admin-section" aria-labelledby="admin-profiles">
      <header className="menu-panel-header">
        <h2 id="admin-profiles" className="menu-panel-title">Characters</h2>
        <button type="button" className="invite-btn invite-btn-primary admin-add" onClick={openNew}>
          <Plus size={14} aria-hidden="true" /> New character
        </button>
      </header>
      {error && <p className="menu-hint is-error" role="alert">{error}</p>}
      {!profiles && !error && <p className="menu-note">Loading…</p>}
      {profiles && (
        <ul className="admin-profile-list">
          {profiles.map((p) => {
            const picture = profilePicture(p.id, p.avatar);
            return (
              <li key={p.id} className={`admin-profile ${p.retired ? "is-retired" : ""}`}>
                <span className="admin-picture" aria-hidden="true">
                  {picture ? <img src={picture} alt="" /> : initialsOf(p.display_name)}
                </span>
                <span className="admin-profile-text">
                  <span className="admin-profile-name">
                    {p.display_name}
                    {p.retired && <span className="admin-retired-badge">Retired</span>}
                  </span>
                  <span className="admin-profile-id">{p.id}</span>
                </span>
                <button type="button" className="icon-btn" onClick={() => open(p.id)} aria-label={`Edit ${p.display_name}`} title="Edit">
                  <Pencil size={15} aria-hidden="true" />
                </button>
              </li>
            );
          })}
        </ul>
      )}

      {/* Floating editor windows: the page behind stays usable. Portalled to <body>: the panel's
          open animation (a transform) would otherwise make it the windows' containing block. */}
      {createPortal(
      <div className="admin-window-dock">
        {windows.map((w, i) => (
          <ProfileWindow
            key={w.key}
            token={token}
            profile={profiles?.find((p) => p.id === w.id) ?? null}
            all={profiles ?? []}
            slot={w.slot}
            z={10 + i}
            onFront={() => setWindows((ws) => (ws.at(-1)?.key === w.key ? ws : front(ws, w.key)))}
            onSaved={(saved) => onSaved(saved, w.key)}
            onClose={() => setWindows((ws) => ws.filter((x) => x.key !== w.key))}
          />
        ))}
      </div>,
      document.body,
      )}
    </section>
  );
}
