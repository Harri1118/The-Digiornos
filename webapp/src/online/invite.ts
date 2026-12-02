// Invite links (/lobby/<id>) and the public lobby list: the pure parts, tested in invite.test.ts.

import { isRunning, type PublicGame } from "./api";

export const inviteUrl = (origin: string, gameId: string) => `${origin.replace(/\/+$/, "")}/lobby/${gameId}`;

// What an invite link shows someone who isn't in the game yet, from the game's public card.
export type InviteState = "open" | "started" | "ended";
export const inviteState = (card: Pick<PublicGame, "status">): InviteState =>
  card.status === "lobby" ? "open" : isRunning(card.status) ? "started" : "ended";

// "Join" from a lobby link, logged out → Log in: the lobby to come back to (and join) once logged
// in. sessionStorage: survives the menu's navigation to the Account panel, not a new tab.
const KEY = "digiornos.invite";

export function rememberInvite(gameId: string) {
  try {
    sessionStorage.setItem(KEY, gameId);
  } catch {
    // storage blocked: after logging in, the player opens the link again
  }
}

export function takeInvite(): string | null {
  try {
    const id = sessionStorage.getItem(KEY);
    sessionStorage.removeItem(KEY);
    return id;
  } catch {
    return null;
  }
}

// A lobby's age for the list: "just now", "5 min ago", "2 h ago".
export function lobbyAge(createdAt: string, now: number): string {
  const minutes = Math.floor((now - Date.parse(createdAt)) / 60_000);
  if (!(minutes >= 1)) return "just now"; // also a clock a little behind the server's, or NaN
  if (minutes < 60) return `${minutes} min ago`;
  return `${Math.floor(minutes / 60)} h ago`;
}

// "2 players · 3 bots", "1 player", no bots part when there are none.
export function lobbyCount(card: Pick<PublicGame, "players" | "bots">): string {
  const players = `${card.players} ${card.players === 1 ? "player" : "players"}`;
  return card.bots ? `${players} · ${card.bots} ${card.bots === 1 ? "bot" : "bots"}` : players;
}

export const gameLength = (minutes: number | null) => (minutes ? `${minutes} min` : "No time limit");
