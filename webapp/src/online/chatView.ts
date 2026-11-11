import type { ChatMessage } from "@/components/ui/chatComposer";
import type { ServerChatMessage } from "./api";

// The server's chat messages as the chat log shows them: text and stickers on my side or theirs (with
// the sender's name in group chats), shared /status cards as shared cards, and system lines ("Silvio
// Dante has joined the sit-down.") as notices across the chat. Pure (tested in chatView.test.ts).
export function toChatMessages(list: ServerChatMessage[], meId: string, nameOf: (playerId: string) => string | undefined, showSender: boolean): ChatMessage[] {
  return list.map((m): ChatMessage => {
    const mine = m.sender_player_id === meId;
    const sender = showSender && !mine ? nameOf(m.sender_player_id) : undefined;
    switch (m.kind) {
      case "sticker":
        return { id: m.id, kind: "sticker", mine, emoji: m.body ?? "", sender };
      case "card":
        return { id: m.id, kind: "system", tone: "info", visibility: "chat", card: m.card ?? undefined, mine, sender: mine ? undefined : nameOf(m.sender_player_id) };
      case "system":
        return { id: m.id, kind: "notice", text: m.body ?? "" };
      default:
        return { id: m.id, kind: "text", mine, text: m.body ?? "", sender };
    }
  });
}
