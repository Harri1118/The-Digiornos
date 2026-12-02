import { useCallback, useEffect, useState, type SubmitEvent } from "react";
import { LogIn, LogOut, RefreshCw, UserPlus } from "lucide-react";
import { DEFAULT_SETTINGS, nameError } from "@/game/setup";
import { logIn, logOut, register, useSession } from "@/online/session";
import { api, type Challenge, type GameRecord } from "@/online/api";
import { ProfileIconView } from "../playerAvatar";
import IconPicker from "./iconPicker";
import MenuPanel from "./menuPanel";

// Online account: Log in / Register (name, password, profile icon); when logged in, who you are and Log out.
// The account is your identity in online games (dev games use Settings).
export default function AccountPanel({ onClose, register: toRegister = false }: { onClose: () => void; register?: boolean }) {
  const session = useSession();
  const [tab, setTab] = useState<"login" | "register">(toRegister ? "register" : "login");
  // Your record over finished online games (GET /me/record).
  const [record, setRecord] = useState<GameRecord | null>(null);
  useEffect(() => {
    if (!session) return setRecord(null);
    let live = true;
    void api.myRecord(session.token).then((r) => live && r.ok && setRecord(r.data));
    return () => {
      live = false;
    };
  }, [session]);

  if (session) {
    const a = session.account;
    return (
      <MenuPanel title="Account" onClose={onClose}>
        <div className="menu-form">
          <div className="menu-profile">
            <span className="menu-profile-avatar" aria-hidden="true">
              <ProfileIconView iconId={a.avatar ?? undefined} />
            </span>
            <span className="menu-profile-text">
              <span className="menu-profile-label">Logged in as</span>
              <span className="menu-profile-name">{a.username}</span>
            </span>
          </div>
          <p className="menu-note">
            {record
              ? record.games_played
                ? `${record.games_played} ${record.games_played === 1 ? "game" : "games"} · ${record.wins} ${record.wins === 1 ? "win" : "wins"} · ${record.podiums} top 3 · average place ${record.average_place?.toFixed(1)}`
                : "No finished games yet."
              : `${a.wins} ${a.wins === 1 ? "win" : "wins"}`}
          </p>
          <div className="menu-form-actions">
            <button type="button" className="menu-btn" onClick={() => void logOut()}>
              <LogOut size={18} aria-hidden="true" /> Log out
            </button>
          </div>
        </div>
      </MenuPanel>
    );
  }

  return (
    <MenuPanel title="Account" onClose={onClose}>
      <div className="mode-switch" role="radiogroup" aria-label="Log in or register">
        <label className="mode-option">
          <input type="radio" name="account-tab" checked={tab === "login"} onChange={() => setTab("login")} className="visually-hidden" />
          <span>
            <LogIn size={15} aria-hidden="true" /> Log in
          </span>
        </label>
        <label className="mode-option">
          <input type="radio" name="account-tab" checked={tab === "register"} onChange={() => setTab("register")} className="visually-hidden" />
          <span>
            <UserPlus size={15} aria-hidden="true" /> Register
          </span>
        </label>
      </div>
      {tab === "login" ? <LoginForm /> : <RegisterForm />}
    </MenuPanel>
  );
}

function LoginForm() {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!username.trim() || !password) return setError("Enter your name and password.");
    setBusy(true);
    const r = await logIn(username, password);
    setBusy(false);
    // On success the session changes and the panel shows the account.
    if (!r.ok) setError(r.status === 401 ? "Wrong name or password." : r.error);
  };

  return (
    <form className="menu-form" onSubmit={handleSubmit} noValidate>
      <div className="menu-field">
        <label htmlFor="login-name" className="menu-label">Name</label>
        <input id="login-name" className="menu-input" value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="username" required />
      </div>
      <div className="menu-field">
        <label htmlFor="login-password" className="menu-label">Password</label>
        <input id="login-password" type="password" className="menu-input" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" required />
      </div>
      <div className="menu-form-actions">
        {error && <span className="menu-hint is-error" role="alert">{error}</span>}
        <button type="submit" className="menu-btn menu-btn-primary" disabled={busy}>
          <LogIn size={18} aria-hidden="true" /> {busy ? "Logging in…" : "Log in"}
        </button>
      </div>
    </form>
  );
}

function RegisterForm() {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [iconId, setIconId] = useState(DEFAULT_SETTINGS.iconId);
  const [touched, setTouched] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The server's question (GET /auth/challenge): one try each, so a new one after every failed attempt.
  const [challenge, setChallenge] = useState<Challenge | null>(null);
  const [challengeError, setChallengeError] = useState<string | null>(null);
  const [answer, setAnswer] = useState("");
  // Same name rules as the dev name (1–24 characters, not a bot character's name).
  const nameProblem = nameError(username);

  const newChallenge = useCallback(async () => {
    setAnswer("");
    const r = await api.challenge();
    setChallenge(r.ok ? r.data : null);
    setChallengeError(r.ok ? null : r.error);
  }, []);
  useEffect(() => {
    void newChallenge();
  }, [newChallenge]);

  const handleSubmit = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    setTouched(true);
    if (nameProblem) return;
    if (!password) return setError("Choose a password.");
    if (!challenge) return setError("Couldn't load the question: try again.");
    if (!answer.trim()) return setError("Answer the question.");
    setBusy(true);
    const r = await register(username.trim(), password, iconId, challenge.token, answer.trim());
    setBusy(false);
    if (!r.ok) {
      setError(r.status === 409 ? "That name is taken." : r.error);
      void newChallenge(); // the question was used up by this attempt
    }
  };

  return (
    <form className="menu-form" onSubmit={handleSubmit} noValidate>
      <div className="menu-field">
        <label htmlFor="register-name" className="menu-label">Name</label>
        <input
          id="register-name"
          className="menu-input"
          value={username}
          onChange={(e) => {
            setUsername(e.target.value);
            setTouched(true);
          }}
          autoComplete="username"
          aria-invalid={touched && !!nameProblem}
          aria-describedby="register-name-hint"
          required
        />
        <span id="register-name-hint" className={`menu-hint ${touched && nameProblem ? "is-error" : ""}`}>
          {touched && nameProblem ? nameProblem : "Shown to the other players."}
        </span>
      </div>
      <div className="menu-field">
        <label htmlFor="register-password" className="menu-label">Password</label>
        <input id="register-password" type="password" className="menu-input" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="new-password" required />
      </div>
      <IconPicker name="register-icon" value={iconId} onChange={setIconId} />
      <div className="menu-field">
        <label htmlFor="register-answer" className="menu-label">
          Quick check: {challenge ? challenge.question : challengeError ? "couldn't load the question." : "loading…"}
        </label>
        <div className="register-challenge">
          <input
            id="register-answer"
            className="menu-input"
            inputMode="numeric"
            autoComplete="off"
            value={answer}
            onChange={(e) => setAnswer(e.target.value)}
            aria-describedby="register-answer-hint"
            required
          />
          <button type="button" className="icon-btn" onClick={() => void newChallenge()} aria-label="Another question" title="Another question">
            <RefreshCw size={15} aria-hidden="true" />
          </button>
        </div>
        <span id="register-answer-hint" className="menu-hint">Answer in digits. It keeps bots from signing up.</span>
      </div>
      <div className="menu-form-actions">
        {error && <span className="menu-hint is-error" role="alert">{error}</span>}
        <button type="submit" className="menu-btn menu-btn-primary" disabled={busy || (touched && !!nameProblem)}>
          <UserPlus size={18} aria-hidden="true" /> {busy ? "Registering…" : "Register"}
        </button>
      </div>
    </form>
  );
}
