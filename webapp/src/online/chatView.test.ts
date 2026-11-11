import { expect, test } from "bun:test";
import type { ServerChatMessage } from "./api";
import { toChatMessages } from "./chatView";

const m = (id: string, sender: string, kind: ServerChatMessage["kind"], body: string | null, card: ServerChatMessage["card"] = null): ServerChatMessage => ({
  id, sender_player_id: sender, kind, body, card, sent_at: "2026-11-11T10:00:00Z",
});
const names: Record<string, string> = { me: "Carmela", sil: "Silvio Dante" };
const nameOf = (id: string) => names[id];

test("text and stickers: my side or theirs; the sender's name in group chats only", () => {
  const list = [m("1", "me", "text", "hi"), m("2", "sil", "text", "yo"), m("3", "sil", "sticker", "🍝")];
  expect(toChatMessages(list, "me", nameOf, true)).toEqual([
    { id: "1", kind: "text", mine: true, text: "hi", sender: undefined },
    { id: "2", kind: "text", mine: false, text: "yo", sender: "Silvio Dante" },
    { id: "3", kind: "sticker", mine: false, emoji: "🍝", sender: "Silvio Dante" },
  ]);
  expect(toChatMessages(list, "me", nameOf, false)[1]).toMatchObject({ sender: undefined });
});

test("a shared /status card: a shared card on the sharer's side, with their name if not mine", () => {
  const card = { title: "Silvio Dante", rows: [{ label: "Balance", value: "$100,000" }] };
  expect(toChatMessages([m("c", "sil", "card", null, card)], "me", nameOf, false)[0]).toEqual({
    id: "c", kind: "system", tone: "info", visibility: "chat", card, mine: false, sender: "Silvio Dante",
  });
  expect(toChatMessages([m("c", "me", "card", null, card)], "me", nameOf, false)[0]).toMatchObject({ mine: true, sender: undefined });
});

test("system lines (sitdown join / leave) are notices", () => {
  expect(toChatMessages([m("s", "sil", "system", "Silvio Dante has joined the sit-down.")], "me", nameOf, true)).toEqual([
    { id: "s", kind: "notice", text: "Silvio Dante has joined the sit-down." },
  ]);
});
