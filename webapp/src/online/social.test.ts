import { describe, expect, test } from "bun:test";
import type { DmThread, ServerChatMessage } from "./api";
import type { LiveFrame } from "./live";
import { channelKey, dmLog, emptySocial, mergeMessages, socialReducer, unreadFrom, type SocialState } from "./social";

const ME = "me", TONY = "tony", SIL = "sil";
const msg = (id: string, sender: string, at: string, extra: Partial<ServerChatMessage> = {}): ServerChatMessage => ({
  id, sender_player_id: sender, kind: "text", body: id, card: null, sent_at: `2026-11-11T10:00:${at}Z`, ...extra,
});
let nextId = 1;
const frame = (type: string, payload: unknown, created_at = "2026-11-11T10:00:00Z"): LiveFrame => ({ id: nextId++, type, payload, created_at });
const ev = (s: SocialState, type: string, payload: unknown) => socialReducer(s, { type: "event", frame: frame(type, payload), me: ME });
const dmChat = (m: ServerChatMessage, other = TONY) => ({ channel: "dm", thread_id: "t1", player_ids: [ME, other], message: m });
const dmKey = channelKey({ kind: "dm", playerId: TONY });

test("mergeMessages: oldest first, each id once, unchanged array when nothing is new", () => {
  const a = [msg("b", ME, "02"), msg("a", ME, "01")].sort(() => 0);
  const merged = mergeMessages([], a);
  expect(merged.map((m) => m.id)).toEqual(["a", "b"]);
  expect(mergeMessages(merged, [msg("a", ME, "01")])).toBe(merged);
  expect(mergeMessages(merged, [msg("c", ME, "00")]).map((m) => m.id)).toEqual(["c", "a", "b"]);
});

describe("DM requests and answers", () => {
  test("a request from them: a 'requested' thread keyed by them; mine: keyed by the recipient", () => {
    let s = ev(emptySocial, "dm_request", { thread_id: "t1", from_player_id: TONY, to_player_id: ME, pitch: "Business.", requested_at: "x" });
    expect(s.threads[TONY]).toMatchObject({ id: "t1", player_id: TONY, requested_by: TONY, status: "requested", pitch: "Business." });
    s = ev(s, "dm_request", { thread_id: "t2", from_player_id: ME, to_player_id: SIL, pitch: "Talk?", requested_at: "x" });
    expect(s.threads[SIL]).toMatchObject({ requested_by: ME, status: "requested" });
  });

  test("an answer updates the status; a request again (after a decline) reopens it", () => {
    let s = ev(emptySocial, "dm_request", { thread_id: "t1", from_player_id: ME, to_player_id: TONY, pitch: "p", requested_at: "x" });
    s = ev(s, "dm_answer", { thread_id: "t1", from_player_id: ME, to_player_id: TONY, status: "declined" });
    expect(s.threads[TONY]!.status).toBe("declined");
    s = ev(s, "dm_request", { thread_id: "t1", from_player_id: ME, to_player_id: TONY, pitch: "again", requested_at: "y" });
    expect(s.threads[TONY]).toMatchObject({ status: "requested", pitch: "again", answered_at: null });
    s = ev(s, "dm_answer", { thread_id: "t1", from_player_id: ME, to_player_id: TONY, status: "accepted" });
    expect(s.threads[TONY]!.status).toBe("accepted");
  });

  test("threads list replaces; a thread from a REST answer upserts", () => {
    const t: DmThread = { id: "t9", player_id: SIL, requested_by: ME, status: "accepted", pitch: "", requested_at: "", answered_at: null, last_message: null };
    let s = socialReducer(emptySocial, { type: "threads", threads: [t] });
    expect(Object.keys(s.threads)).toEqual([SIL]);
    s = socialReducer(s, { type: "thread", thread: { ...t, status: "declined" } });
    expect(s.threads[SIL]!.status).toBe("declined");
  });
});

describe("chat", () => {
  test("a DM from them: appended, counted unread while the window is closed; read when opened", () => {
    let s = ev(emptySocial, "chat", dmChat(msg("m1", TONY, "01")));
    s = ev(s, "chat", dmChat(msg("m2", TONY, "02")));
    expect(s.messages[dmKey]!.map((m) => m.id)).toEqual(["m1", "m2"]);
    expect(unreadFrom(s, TONY)).toBe(2);
    s = socialReducer(s, { type: "open", channel: { kind: "dm", playerId: TONY }, open: true });
    expect(unreadFrom(s, TONY)).toBe(0);
    s = ev(s, "chat", dmChat(msg("m3", TONY, "03")));
    expect(unreadFrom(s, TONY)).toBe(0); // open: read
  });

  test("the same message twice (event + REST answer, or a replay) is kept once and counted once", () => {
    const m = msg("m1", TONY, "01");
    let s = ev(emptySocial, "chat", dmChat(m));
    s = ev(s, "chat", dmChat(m));
    expect(s.messages[dmKey]).toHaveLength(1);
    expect(unreadFrom(s, TONY)).toBe(1);
  });

  test("my own message: never unread; the REST answer and its event merge", () => {
    const mine = msg("m1", ME, "01");
    let s = socialReducer(emptySocial, { type: "sent", channel: { kind: "dm", playerId: TONY }, message: mine });
    s = ev(s, "chat", dmChat(mine));
    expect(s.messages[dmKey]).toHaveLength(1);
    expect(unreadFrom(s, TONY)).toBe(0);
  });

  test("sitdown chat: system join/leave lines are kept, not counted unread", () => {
    const key = channelKey({ kind: "sitdown", sitdownId: "s1" });
    let s = ev(emptySocial, "chat", { channel: "sitdown", sitdown_id: "s1", message: msg("j", SIL, "01", { kind: "system", body: "Silvio Dante has joined the sit-down." }) });
    s = ev(s, "chat", { channel: "sitdown", sitdown_id: "s1", message: msg("t", SIL, "02") });
    expect(s.messages[key]!.map((m) => m.kind)).toEqual(["system", "text"]);
    expect(s.unread[key]).toBe(1);
  });

  test("history pages: merged with live messages, cursor kept; null = no older", () => {
    const ch = { kind: "dm" as const, playerId: TONY };
    let s = ev(emptySocial, "chat", dmChat(msg("m3", TONY, "03")));
    s = socialReducer(s, { type: "history", channel: ch, messages: [msg("m2", TONY, "02"), msg("m3", TONY, "03")], nextBefore: "m2" });
    expect(s.messages[dmKey]!.map((m) => m.id)).toEqual(["m2", "m3"]);
    expect(s.older[dmKey]).toBe("m2");
    s = socialReducer(s, { type: "history", channel: ch, messages: [msg("m1", TONY, "01")], nextBefore: null });
    expect(s.messages[dmKey]!.map((m) => m.id)).toEqual(["m1", "m2", "m3"]);
    expect(s.older[dmKey]).toBeNull();
  });

  test("sitdown_ended drops its messages, cursor and unread", () => {
    const key = channelKey({ kind: "sitdown", sitdownId: "s1" });
    let s = ev(emptySocial, "chat", { channel: "sitdown", sitdown_id: "s1", message: msg("t", SIL, "02") });
    s = ev(s, "sitdown_ended", { sitdown_id: "s1", by_player_id: SIL, reason: "salute" });
    expect(s.messages[key]).toBeUndefined();
    expect(s.unread[key]).toBeUndefined();
  });
});

test("crew invites I sent: pending until answered; invites to me are ignored here", () => {
  const invite = { id: "i1", from_player_id: ME, to_player_id: SIL };
  let s = ev(emptySocial, "crew_invite", { action: "sent", invite });
  expect(s.sentCrewInvites).toEqual({ [SIL]: "i1" });
  s = ev(s, "crew_invite", { action: "declined", invite });
  expect(s.sentCrewInvites).toEqual({});
  expect(ev(emptySocial, "crew_invite", { action: "sent", invite: { id: "i2", from_player_id: TONY, to_player_id: ME } })).toEqual(emptySocial);
});

test("unknown event types change nothing", () => {
  expect(ev(emptySocial, "penalty", {})).toBe(emptySocial);
});

describe("dmLog: what a DM window shows", () => {
  const accepted: DmThread = {
    id: "t1", player_id: TONY, requested_by: TONY, status: "accepted", pitch: "Admin. Tony Soprano.",
    requested_at: "2026-11-11T10:00:01Z", answered_at: "2026-11-11T10:00:02Z", last_message: null,
  };

  test("an accepted thread with only a pitch: the pitch, as the requester's line", () => {
    expect(dmLog(accepted, [])).toEqual([
      { id: "pitch:t1", sender_player_id: TONY, kind: "text", body: "Admin. Tony Soprano.", card: null, sent_at: accepted.requested_at },
    ]);
  });

  test("the pitch first, then every message since, in order (also after a re-ask: the pitch at its time)", () => {
    const later = [msg("m1", ME, "05"), msg("m2", TONY, "07")];
    expect(dmLog(accepted, later).map((m) => m.id)).toEqual(["pitch:t1", "m1", "m2"]);
    const reasked = { ...accepted, requested_at: "2026-11-11T10:00:06Z" };
    expect(dmLog(reasked, later).map((m) => m.id)).toEqual(["m1", "pitch:t1", "m2"]);
  });

  test("no pitch (or no thread): just the messages", () => {
    const list = [msg("m1", ME, "05")];
    expect(dmLog({ ...accepted, pitch: "" }, list)).toBe(list);
    expect(dmLog(undefined, [])).toEqual([]);
  });

  test("a live message after the accept joins the log after the pitch", () => {
    let s = socialReducer(emptySocial, { type: "thread", thread: accepted });
    s = socialReducer(s, { type: "history", channel: { kind: "dm", playerId: TONY }, messages: [], nextBefore: null });
    s = ev(s, "chat", dmChat(msg("m1", TONY, "09")));
    expect(dmLog(s.threads[TONY], s.messages[dmKey]!).map((m) => m.body)).toEqual(["Admin. Tony Soprano.", "m1"]);
    expect(s.threads[TONY]!.last_message?.id).toBe("m1");
  });
});
