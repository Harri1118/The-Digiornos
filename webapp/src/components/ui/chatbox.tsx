import { useState } from "react";
import { Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import type { Player } from "@/entities/player/player";
import { useUiActions } from "@/context/uiActions";
import { AvatarContent } from "../playerAvatar";
import ChatComposer, { ChatLog, type ChatMessage } from "./chatComposer";

type ChatBoxProps = {
  // Shown in a header bar, with a close button when onClose is given.
  title?: string;
  // The other player: their avatar next to the title opens their stats.
  player?: Player;
  onClose?: () => void;
};

// A dev game's DM window: starts empty (I write first), and nobody answers (dev bots don't talk;
// real replies come from agents in online games).
export default function ChatBox({ title, player, onClose }: ChatBoxProps) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [draft, setDraft] = useState("");
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);
  const { openPlayerStats } = useUiActions();

  const post = (message: ChatMessage) => setMessages((prev) => [...prev, message]);

  return (
    <div
      className={`chatbox ${minimized ? "is-minimized" : ""}`}
      ref={drag.ref}
      style={drag.style}
      role={title ? "dialog" : undefined}
      aria-label={title ? `Chat with ${title}` : undefined}
    >
      {title && (
        // The header is the drag handle (its buttons still click normally).
        <div className="chatbox-header chatbox-header-draggable" onPointerDown={drag.onPointerDown}>
          <span className="chatbox-person">
            {player && (
              <button
                type="button"
                className="avatar-btn other-player-avatar other-player-avatar-opponent chatbox-person-avatar"
                aria-label={`Show ${player.name}'s stats`}
                title="Show stats"
                onClick={() => openPlayerStats(player.id)}
              >
                <AvatarContent player={player} />
              </button>
            )}
            <span className="chatbox-title">{title}</span>
          </span>
          <span className="window-controls">
            <button
              type="button"
              className="icon-btn"
              onClick={() => setMinimized((m) => !m)}
              aria-label={minimized ? "Restore chat" : "Minimize chat"}
              title={minimized ? "Restore" : "Minimize"}
            >
              {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
            </button>
            {onClose && (
              <button type="button" className="icon-btn" onClick={onClose} aria-label="Close chat" title="Close">
                <X size={16} aria-hidden="true" />
              </button>
            )}
          </span>
        </div>
      )}
      {/* Minimized: only the header shows. Messages and the draft live in state, so nothing is lost. */}
      {!minimized && (
        <>
          <ChatLog messages={messages} empty="Say something to start the conversation." />
          <ChatComposer onPost={post} value={draft} onChange={setDraft} />
        </>
      )}
    </div>
  );
}
