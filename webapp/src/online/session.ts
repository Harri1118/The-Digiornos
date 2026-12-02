import { useSyncExternalStore } from "react";
import { api, type Account, type Result } from "./api";

// The logged-in account for online games: the session token (sent as `Authorization: Bearer`) and
// the account, kept in localStorage so it survives reloads. Components read it with useSession().

export type Session = { token: string; account: Account };

const KEY = "digiornos.session";
const listeners = new Set<() => void>();
let current: Session | null = read();

function read(): Session | null {
  try {
    const s = JSON.parse(localStorage.getItem(KEY) ?? "null") as Session | null;
    return s && typeof s.token === "string" && s.account?.id ? s : null;
  } catch {
    return null;
  }
}

function set(session: Session | null) {
  current = session;
  try {
    if (session) localStorage.setItem(KEY, JSON.stringify(session));
    else localStorage.removeItem(KEY);
  } catch {
    // storage blocked: the session lasts until the page reloads
  }
  listeners.forEach((l) => l());
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

export const getSession = () => current;
export const useSession = () => useSyncExternalStore(subscribe, getSession);

export async function logIn(username: string, password: string): Promise<Result<Session>> {
  const r = await api.login(username, password);
  if (!r.ok) return r;
  // Only GET /me says whether the account is an admin (the menu's Admin link).
  const me = await api.me(r.data.token);
  const session = { token: r.data.token, account: me.ok ? me.data : r.data.account };
  set(session);
  return { ok: true, data: session };
}

// Registers (with an answered challenge), then logs straight in (registering doesn't open a session by itself).
export async function register(username: string, password: string, avatar: string, challengeToken: string, answer: string): Promise<Result<Session>> {
  const r = await api.register(username, password, avatar, challengeToken, answer);
  if (!r.ok) return r;
  return logIn(username, password);
}

// The stored session, or (none) a new guest account ("Play now"), stored like any session.
async function sessionOrGuest(): Promise<Result<Session>> {
  if (current) return { ok: true, data: current };
  const g = await api.guest();
  if (!g.ok) return g;
  set(g.data);
  return g;
}

// `call` with the stored session, or (none) a new guest's. A stored session the server no longer
// knows (e.g. a guest deleted after a day idle) is dropped and a new guest made, once.
async function asSessionOrGuest<T>(call: (token: string) => Promise<Result<T>>): Promise<Result<T>> {
  let s = await sessionOrGuest();
  if (!s.ok) return s;
  let r = await call(s.data.token);
  if (!r.ok && r.status === 401) {
    set(null);
    s = await sessionOrGuest();
    if (!s.ok) return s;
    r = await call(s.data.token);
  }
  return r;
}

// "Play now": a game against the bots, already started, for the logged-in account or a new guest.
// Resolves to the game's id.
export async function playNow(): Promise<Result<string>> {
  const r = await asSessionOrGuest(api.quickGame);
  return r.ok ? { ok: true, data: r.data.id } : r;
}

// An invite link's "Play as guest" (or a logged-in join): joins the lobby as the stored account,
// or as a new guest when there's none. Refusals (the caps' 409, a started game) are passed on.
export async function joinAsGuest(gameId: string): Promise<Result<unknown>> {
  return asSessionOrGuest((token) => api.join(token, gameId));
}

export async function logOut() {
  const s = current;
  set(null);
  if (s) await api.logout(s.token); // best effort: the session is gone here either way
}

// Called by API users on a 401: the token expired or was revoked, so forget it.
export function dropSession() {
  set(null);
}

// Checks the stored session is still live (and refreshes the account). An unreachable server keeps it.
export async function checkSession() {
  const s = current;
  if (!s) return;
  const r = await api.me(s.token);
  if (r.ok) set({ token: s.token, account: r.data });
  else if (r.status === 401) set(null);
}
