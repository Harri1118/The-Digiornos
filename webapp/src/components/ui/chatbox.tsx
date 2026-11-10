import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { Maximize2, Minus, SendHorizontal, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";

type Message = {
  id: string;
  text: string;
  isBot: boolean;
};

type ChatBoxProps = {
  // Shown in a header bar, with a close button when onClose is given.
  title?: string;
  onClose?: () => void;
};

export default function ChatBox({ title, onClose }: ChatBoxProps) {
  const [messages, setMessages] = useState<Message[]>([
    { id: "welcome", text: "Hello! How can I help you today?", isBot: true },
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

    // Simulate bot response after 1 second
    setTimeout(() => {
      setMessages((prev) => [
        ...prev,
        { id: crypto.randomUUID(), text: `Got your message: ${text}`, isBot: true },
      ]);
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
          <span className="chatbox-title">{title}</span>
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
          <div className="chatbox-log" ref={logRef} role="log" aria-live="polite">
            {messages.map((msg) => (
              <div key={msg.id} className={`chatbox-msg ${msg.isBot ? "chatbox-msg-bot" : "chatbox-msg-user"}`}>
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
