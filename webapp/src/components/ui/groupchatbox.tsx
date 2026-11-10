import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { Maximize2, Minus, SendHorizontal } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import type { Player } from "@/entities/player/player";

type Message = {
  id: string;
  text: string;
  isBot: boolean;
  // Which member said it (bot replies only); omitted for system notices.
  sender?: string;
};

type GroupChatBoxProps = {
  members: Player[];
  // Ends the sitdown (the "Salute" button).
  onSalute: () => void;
};

// Group chat for a sitdown: a floating, draggable window like ChatBox, titled with every member's name.
export default function GroupChatBox({ members, onSalute }: GroupChatBoxProps) {
  const names = members.map((m) => m.name).join(", ");
  const [messages, setMessages] = useState<Message[]>([
    { id: "welcome", text: `Sitdown started with ${names}.`, isBot: true },
  ]);
  const [inputValue, setInputValue] = useState("");
  const logRef = useRef<HTMLDivElement>(null);
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);

  // Keep the newest message in view (also after restoring from minimized).
  // Scrolls only the message list, never the page or sidebar around it.
  useEffect(() => {
    const log = logRef.current;
    if (log) log.scrollTo({ top: log.scrollHeight, behavior: "smooth" });
  }, [messages, minimized]);

  // A <form> submit covers both the Send button and Enter in the input.
  const handleSend = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    const text = inputValue.trim();
    if (!text) return;

    setMessages((prev) => [...prev, { id: crypto.randomUUID(), text, isBot: false }]);
    setInputValue("");

    // Simulate a reply from a random member after 1 second
    setTimeout(() => {
      const sender = members[Math.floor(Math.random() * members.length)]?.name;
      setMessages((prev) => [
        ...prev,
        { id: crypto.randomUUID(), text: `Got your message: ${text}`, isBot: true, sender },
      ]);
    }, 1000);
  };

  return (
    <div
      className={`chatbox ${minimized ? "is-minimized" : ""}`}
      ref={drag.ref}
      style={drag.style}
      role="dialog"
      aria-label={`Sitdown with ${names}`}
    >
      {/* The header is the drag handle (its buttons still click normally). */}
      <div className="chatbox-header chatbox-header-draggable" onPointerDown={drag.onPointerDown}>
        <span className="chatbox-title" title={names}>{names}</span>
        <span className="window-controls">
          <button
            type="button"
            className="icon-btn"
            onClick={() => setMinimized((m) => !m)}
            aria-label={minimized ? "Restore sitdown" : "Minimize sitdown"}
            title={minimized ? "Restore" : "Minimize"}
          >
            {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
          </button>
          <button type="button" className="salute-btn" onClick={onSalute} title="End the sitdown">
            Salute
          </button>
        </span>
      </div>
      {/* Minimized: only the header shows. Messages and the draft live in state, so nothing is lost. */}
      {!minimized && (
        <>
          <div className="chatbox-log" ref={logRef} role="log" aria-live="polite">
            {messages.map((msg) => (
              <div key={msg.id} className={`chatbox-msg ${msg.isBot ? "chatbox-msg-bot" : "chatbox-msg-user"}`}>
                {msg.sender && <span className="chatbox-sender">{msg.sender}</span>}
                {msg.text}
              </div>
            ))}
          </div>
          <form className="chatbox-input-area" onSubmit={handleSend}>
            <input
              type="text"
              className="chatbox-input"
              value={inputValue}
              onChange={(e) => setInputValue(e.target.value)}
              placeholder="Type a message..."
              aria-label="Message"
            />
            <button type="submit" className="chatbox-send" disabled={!inputValue.trim()}>
              <SendHorizontal size={16} aria-hidden="true" /> Send
            </button>
          </form>
        </>
      )}
    </div>
  );
}
