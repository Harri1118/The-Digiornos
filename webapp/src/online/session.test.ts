import { afterEach, beforeEach, expect, spyOn, test, type Mock } from "bun:test";
import { api, type Account, type Game } from "./api";
import { dropSession, getSession, logIn, playNow } from "./session";

const account = (over: Partial<Account> = {}): Account => ({
  id: "a1",
  kind: "human",
  username: "Guest 4821",
  avatar: "pizza",
  profile_id: null,
  wins: 0,
  losses: 0,
  created_at: "2026-12-02T00:00:00Z",
  guest: true,
  ...over,
});
const game = (id: string) => ({ id, status: "in_progress" }) as Game;

let guest: Mock<typeof api.guest>;
let quick: Mock<typeof api.quickGame>;
beforeEach(() => {
  dropSession();
  guest = spyOn(api, "guest").mockImplementation(async () => ({ ok: true, data: { token: "guest-token", account: account() } }));
  quick = spyOn(api, "quickGame").mockImplementation(async () => ({ ok: true, data: game("g1") }));
});
afterEach(() => {
  guest.mockRestore();
  quick.mockRestore();
});

test("Play now without a session makes a guest, stores its session and starts a game", async () => {
  expect(await playNow()).toEqual({ ok: true, data: "g1" });
  expect(guest).toHaveBeenCalledTimes(1);
  expect(quick).toHaveBeenCalledWith("guest-token");
  expect(getSession()).toEqual({ token: "guest-token", account: account() });
});

test("Play now when logged in uses the account, no guest", async () => {
  const login = spyOn(api, "login").mockImplementation(async () => ({ ok: true, data: { token: "t", account: account({ guest: false, username: "tony" }) } }));
  const me = spyOn(api, "me").mockImplementation(async () => ({ ok: true, data: account({ guest: false, username: "tony" }) }));
  await logIn("tony", "pw");
  expect(await playNow()).toEqual({ ok: true, data: "g1" });
  expect(guest).not.toHaveBeenCalled();
  expect(quick).toHaveBeenCalledWith("t");
  expect(getSession()?.account.username).toBe("tony");
  login.mockRestore();
  me.mockRestore();
});

test("a session the server dropped (401) is replaced by a new guest, once", async () => {
  quick.mockImplementationOnce(async () => ({ ok: false, status: 401, error: "invalid or expired session" }));
  guest
    .mockImplementationOnce(async () => ({ ok: true, data: { token: "old", account: account() } }))
    .mockImplementationOnce(async () => ({ ok: true, data: { token: "new", account: account({ id: "a2" }) } }));
  expect(await playNow()).toEqual({ ok: true, data: "g1" });
  expect(quick.mock.calls.map((c) => c[0])).toEqual(["old", "new"]);
  expect(getSession()?.token).toBe("new");

  // A second 401 isn't retried again: the error is shown.
  quick.mockImplementation(async () => ({ ok: false, status: 401, error: "invalid or expired session" }));
  expect(await playNow()).toEqual({ ok: false, status: 401, error: "invalid or expired session" });
  expect(quick).toHaveBeenCalledTimes(4);
});

test("refusals are passed on as they are: the guest limit, the one-game cap", async () => {
  guest.mockImplementationOnce(async () => ({ ok: false, status: 429, error: "Too many guest accounts from your address: try again in 360 seconds." }));
  expect(await playNow()).toEqual({ ok: false, status: 429, error: "Too many guest accounts from your address: try again in 360 seconds." });
  expect(quick).not.toHaveBeenCalled();
  expect(getSession()).toBeNull();

  const capped = { ok: false as const, status: 409, error: "You're already in a game: guests play one game at a time." };
  quick.mockImplementationOnce(async () => capped);
  expect(await playNow()).toEqual(capped);
  expect(getSession()?.token).toBe("guest-token"); // the guest stays logged in
});
