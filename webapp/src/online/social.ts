import type { LiveFrame } from "./live";
import type { DmThread, ServerChatMessage } from "./api";

// Online social state that isn't in the snapshot: DM threads, the messages of each open conversation
// (a DM with a player, or a sitdown), how much older history is left, unread counts, and the crew
// invites I've sent. Updated by live events and by REST answers through one pure reducer (tested in
// social.test.ts); applying anything twice is harmless (messages dedupe by id, threads by player).
// Everything else social (crews, invites to me, my sitdowns, news) is in the snapshot.

export type Channel = { kind: "dm"; playerId: string } | { kind: "sitdown"; sitdownId: string };
export const channelKey = (c: Channel) => (c.kind === "dm" ? `dm:${c.playerId}` : `sitdown:${c.sitdownId}`);

export type SocialState = {
  threads: Record<string, DmThread>; // by the other player's id
  messages: Record<string, ServerChatMessage[]>; // by channel key; oldest first, each once
  older: Record<string, string | null>; // the cursor for older history: missing = not loaded yet, null = none left
  unread: Record<string, number>; // by channel key, while its window isn't open
  open: Record<string, boolean>; // channel windows on screen (their messages count as read)
  sentCrewInvites: Record<string, string>; // invitee's player id → invite id, while pending
};

export const emptySocial: SocialState = { threads: {}, messages: {}, older: {}, unread: {}, open: {}, sentCrewInvites: {} };

export type SocialAction =
  | { type: "threads"; threads: DmThread[] }
  | { type: "thread"; thread: DmThread }
  | { type: "event"; frame: LiveFrame; me: string }
  // A page of history (newest page first, then older ones): merged in, with the cursor for the next.
  | { type: "history"; channel: Channel; messages: ServerChatMessage[]; nextBefore: string | null }
  // My own message, from the REST answer (its `chat` event may come before or after).
  | { type: "sent"; channel: Channel; message: ServerChatMessage }
  | { type: "open"; channel: Channel; open: boolean }
  | { type: "crewInviteSent"; toPlayerId: string; inviteId: string };

// Messages of a channel, oldest first, each id once.
export function mergeMessages(a: ServerChatMessage[], b: ServerChatMessage[]): ServerChatMessage[] {
  if (!b.length) return a;
  const byId = new Map(a.map((m) => [m.id, m]));
  let added = false;
  for (const m of b) {
    if (!byId.has(m.id)) added = true;
    byId.set(m.id, m);
  }
  if (!added && a.length === byId.size) return a;
  return [...byId.values()].sort((x, y) => x.sent_at.localeCompare(y.sent_at) || x.id.localeCompare(y.id));
}

const omit = <T,>(rec: Record<string, T>, key: string): Record<string, T> => {
  if (!(key in rec)) return rec;
  const { [key]: _gone, ...rest } = rec;
  return rest;
};

function addMessage(s: SocialState, key: string, message: ServerChatMessage, me: string): SocialState {
  const before = s.messages[key] ?? [];
  const after = mergeMessages(before, [message]);
  if (after === before) return s; // already there
  const counts = message.sender_player_id !== me && message.kind !== "system" && !s.open[key];
  return {
    ...s,
    messages: { ...s.messages, [key]: after },
    unread: counts ? { ...s.unread, [key]: (s.unread[key] ?? 0) + 1 } : s.unread,
  };
}

export function socialReducer(s: SocialState, a: SocialAction): SocialState {
  switch (a.type) {
    case "threads":
      return { ...s, threads: Object.fromEntries(a.threads.map((t) => [t.player_id, t])) };
    case "thread":
      return { ...s, threads: { ...s.threads, [a.thread.player_id]: a.thread } };
    case "history": {
      const key = channelKey(a.channel);
      return { ...s, messages: { ...s.messages, [key]: mergeMessages(s.messages[key] ?? [], a.messages) }, older: { ...s.older, [key]: a.nextBefore } };
    }
    case "sent":
      return addMessage(s, channelKey(a.channel), a.message, a.message.sender_player_id);
    case "open": {
      const key = channelKey(a.channel);
      return { ...s, open: { ...s.open, [key]: a.open }, unread: a.open ? omit(s.unread, key) : s.unread };
    }
    case "crewInviteSent":
      return { ...s, sentCrewInvites: { ...s.sentCrewInvites, [a.toPlayerId]: a.inviteId } };
    case "event":
      return applyEvent(s, a.frame, a.me);
  }
}

type DmRequestPayload = { thread_id: string; from_player_id: string; to_player_id: string; pitch: string; requested_at: string };
type DmAnswerPayload = { thread_id: string; from_player_id: string; to_player_id: string; status: "accepted" | "declined" };
type ChatPayload =
  | { channel: "dm"; thread_id: string; player_ids: string[]; message: ServerChatMessage }
  | { channel: "sitdown"; sitdown_id: string; message: ServerChatMessage };
type CrewInvitePayload = { action: "sent" | "accepted" | "declined"; invite: { id: string; from_player_id: string; to_player_id: string } };

function applyEvent(s: SocialState, frame: LiveFrame, me: string): SocialState {
  switch (frame.type) {
    case "dm_request": {
      const p = frame.payload as DmRequestPayload;
      const other = p.from_player_id === me ? p.to_player_id : p.from_player_id;
      const old = s.threads[other];
      const thread: DmThread = {
        id: p.thread_id,
        player_id: other,
        requested_by: p.from_player_id,
        status: "requested",
        pitch: p.pitch,
        requested_at: p.requested_at,
        answered_at: null,
        last_message: old?.last_message ?? null,
      };
      return { ...s, threads: { ...s.threads, [other]: thread } };
    }
    case "dm_answer": {
      const p = frame.payload as DmAnswerPayload;
      const other = p.from_player_id === me ? p.to_player_id : p.from_player_id;
      const old = s.threads[other];
      if (!old) return s; // the list (refetched on reconnect) brings it
      return { ...s, threads: { ...s.threads, [other]: { ...old, status: p.status, answered_at: frame.created_at } } };
    }
    case "chat": {
      const p = frame.payload as ChatPayload;
      if (p.channel === "dm") {
        const other = p.player_ids.find((id) => id !== me) ?? me;
        const next = addMessage(s, channelKey({ kind: "dm", playerId: other }), p.message, me);
        const thread = next.threads[other];
        return thread ? { ...next, threads: { ...next.threads, [other]: { ...thread, last_message: p.message } } } : next;
      }
      return addMessage(s, channelKey({ kind: "sitdown", sitdownId: p.sitdown_id }), p.message, me);
    }
    case "sitdown_ended": {
      // Its messages are deleted on the server: drop them here too.
      const key = channelKey({ kind: "sitdown", sitdownId: (frame.payload as { sitdown_id: string }).sitdown_id });
      return { ...s, messages: omit(s.messages, key), older: omit(s.older, key), unread: omit(s.unread, key) };
    }
    case "crew_invite": {
      const p = frame.payload as CrewInvitePayload;
      if (p.invite.from_player_id !== me) return s; // invites to me come with the snapshot
      return p.action === "sent"
        ? { ...s, sentCrewInvites: { ...s.sentCrewInvites, [p.invite.to_player_id]: p.invite.id } }
        : { ...s, sentCrewInvites: omit(s.sentCrewInvites, p.invite.to_player_id) };
    }
    default:
      return s;
  }
}

// Unread messages in DMs with this player.
export const unreadFrom = (s: SocialState, playerId: string) => s.unread[channelKey({ kind: "dm", playerId })] ?? 0;

// What a DM window shows: the request's pitch (kept on the thread, not stored as a message) as the
// requester's line at the time they asked, among the thread's messages, oldest first.
export function dmLog(thread: DmThread | undefined, messages: ServerChatMessage[]): ServerChatMessage[] {
  if (!thread?.pitch) return messages;
  const pitch: ServerChatMessage = { id: `pitch:${thread.id}`, sender_player_id: thread.requested_by, kind: "text", body: thread.pitch, card: null, sent_at: thread.requested_at };
  return mergeMessages(messages, [pitch]);
}
