import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import InviteCard from "@/components/menu/inviteCard";
import type { PublicGame } from "./api";
import { gameLength, inviteState, inviteUrl, lobbyAge, lobbyCount, rememberInvite, takeInvite } from "./invite";

const card = (over: Partial<PublicGame> = {}): PublicGame => ({
  id: "g1",
  status: "lobby",
  host_name: "Tony",
  players: 2,
  bots: 1,
  duration_minutes: 10,
  starting_balance: 100_000,
  created_at: "2026-12-02T12:00:00Z",
  ...over,
});
const noop = () => {};
const render = (c: PublicGame, loggedIn: boolean) =>
  renderToStaticMarkup(<InviteCard card={c} loggedIn={loggedIn} busy={false} onJoin={noop} onLogIn={noop} onBack={noop} />).replaceAll("&#x27;", "'");

test("the invite link is the lobby's URL on this site", () => {
  expect(inviteUrl("https://digiornos.example", "g1")).toBe("https://digiornos.example/lobby/g1");
  expect(inviteUrl("http://localhost:3000/", "g1")).toBe("http://localhost:3000/lobby/g1");
});

test("a card's status: open lobby, started (either running name), ended", () => {
  expect(inviteState(card())).toBe("open");
  expect(inviteState(card({ status: "in_progress" }))).toBe("started");
  expect(inviteState(card({ status: "active" }))).toBe("started");
  expect(inviteState(card({ status: "ended" }))).toBe("ended");
});

test("the remembered invite is taken once; blocked storage is no invite", () => {
  const saved = globalThis.sessionStorage;
  const store = new Map<string, string>();
  globalThis.sessionStorage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) } as unknown as Storage;
  try {
    expect(takeInvite()).toBeNull();
    rememberInvite("g1");
    expect(takeInvite()).toBe("g1");
    expect(takeInvite()).toBeNull();
  } finally {
    globalThis.sessionStorage = saved;
  }
  rememberInvite("g2"); // no sessionStorage here: neither throws
  expect(takeInvite()).toBeNull();
});

test("a lobby's age, count and length", () => {
  const t = Date.parse("2026-12-02T12:00:00Z");
  expect(lobbyAge("2026-12-02T12:00:00Z", t + 30_000)).toBe("just now");
  expect(lobbyAge("2026-12-02T12:00:00Z", t - 5_000)).toBe("just now"); // our clock behind the server's
  expect(lobbyAge("2026-12-02T12:00:00Z", t + 5 * 60_000)).toBe("5 min ago");
  expect(lobbyAge("2026-12-02T12:00:00Z", t + 125 * 60_000)).toBe("2 h ago");
  expect(lobbyAge("garbage", t)).toBe("just now");
  expect(lobbyCount(card())).toBe("2 players · 1 bot");
  expect(lobbyCount(card({ players: 1, bots: 0 }))).toBe("1 player");
  expect(lobbyCount(card({ bots: 3 }))).toBe("2 players · 3 bots");
  expect(gameLength(10)).toBe("10 min");
  expect(gameLength(null)).toBe("No time limit");
});

test("logged out, an open lobby's link offers a guest or a login", () => {
  const html = render(card(), false);
  expect(html).toContain("<strong>Tony</strong> invites you to a game.");
  expect(html).toContain("2 players · 1 bot · 10 min · $100,000 each");
  expect(html).toContain("Play as guest");
  expect(html).toContain("Log in or register");
  expect(html).not.toContain("Join this game");
});

test("logged in, it offers Join", () => {
  const html = render(card(), true);
  expect(html).toContain("Join this game");
  expect(html).not.toContain("Play as guest");
});

test("a started or ended game's link says so and only goes back to the menu", () => {
  for (const [status, text] of [
    ["in_progress", "This game already started."],
    ["ended", "This game is over."],
  ] as const) {
    const html = render(card({ status }), false);
    expect(html).toContain(text);
    expect(html).toContain("Back to the menu");
    expect(html).not.toContain("Play as guest");
    expect(html).not.toContain("Join this game");
  }
});
