import { useState } from "react";
import { Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import ChatComposer, { ChatLog, chatMessage, type ChatMessage } from "./chatComposer";

type ChatBoxProps = {
  // Shown in a header bar, with a close button when onClose is given.
  title?: string;
  // Profile picture shown next to the title (the other player's), if they have one.
  avatar?: string;
  onClose?: () => void;
};

export default function ChatBox({ title, avatar, onClose }: ChatBoxProps) {
  const [messages, setMessages] = useState<ChatMessage[]>([
    { id: "welcome", kind: "text", text: "Hello! How can I help you today?", mine: false },
  ]);
  const [draft, setDraft] = useState("");
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);

  const post = (message: ChatMessage) => {
    setMessages((prev) => [...prev, message]);
    // Simulate a reply after 1 second to what the user says (not to command results).
    if (message.kind === "system" || message.kind === "notice") return;
    const said = message.kind === "text" ? message.text : message.emoji;
    setTimeout(() => {
      setMessages((prev) => [...prev, chatMessage({ kind: "text", text: `Got your message: ${said}`, mine: false })]);
    }, 1000);
  };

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
            {avatar && <img className="chatbox-avatar" src={avatar} alt="" />}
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
          <ChatLog messages={messages} />
          <ChatComposer onPost={post} value={draft} onChange={setDraft} />
        </>
      )}
    </div>
  );
}
