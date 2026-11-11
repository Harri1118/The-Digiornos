import { useEffect, useRef, useState } from "react";
import { ChevronDown, Maximize2, Minus } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import type { Player } from "@/entities/player/player";
import ChatComposer, { ChatLog, chatMessage, type ChatMessage } from "./chatComposer";
import { useGame } from "@/context/gameContext";
import { PLAYER_AVATARS } from "@/data/playerAvatars";
import { isJailed } from "@/game/rules";

const initialsOf = (name: string) => name.split(" ").map((w) => w[0]).join("").slice(0, 2);

type GroupChatBoxProps = {
  members: Player[];
  // Ends the sitdown (the "Salute" button).
  onSalute: () => void;
};

// Group chat for a sitdown: a floating, draggable window like ChatBox, titled "Sitdown"; a dropdown lists who's in it.
export default function GroupChatBox({ members, onSalute }: GroupChatBoxProps) {
  const names = members.map((m) => m.name).join(", ");
  // The opening notice has no sender; member replies name who said them.
  const [messages, setMessages] = useState<ChatMessage[]>([
    { id: "welcome", kind: "text", text: `Sitdown started with ${names}.`, mine: false },
  ]);
  const [draft, setDraft] = useState("");
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);
  const { me, getPlayer } = useGame();
  // "Who's here" dropdown: you first, then the members (live status, e.g. jailed).
  const [membersOpen, setMembersOpen] = useState(false);
  const membersRef = useRef<HTMLSpanElement>(null);
  const everyone = [me, ...members.map((m) => getPlayer(m.id) ?? m)];

  // Close the dropdown on an outside click or Escape.
  useEffect(() => {
    if (!membersOpen) return;
    const onPointer = (e: MouseEvent) => {
      if (!membersRef.current?.contains(e.target as Node)) setMembersOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setMembersOpen(false);
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [membersOpen]);

  const post = (message: ChatMessage) => {
    setMessages((prev) => [...prev, message]);
    // Simulate a reply from a random member after 1 second to what the user says (not to command results).
    if (message.kind === "system") return;
    const said = message.kind === "text" ? message.text : message.emoji;
    setTimeout(() => {
      const sender = members[Math.floor(Math.random() * members.length)]?.name;
      setMessages((prev) => [...prev, chatMessage({ kind: "text", text: `Got your message: ${said}`, mine: false, sender })]);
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
        <span className="sitdown-members-wrap" ref={membersRef}>
          <button
            type="button"
            className="sitdown-title-btn"
            onClick={() => setMembersOpen((o) => !o)}
            aria-haspopup="true"
            aria-expanded={membersOpen}
            title={names}
          >
            <span className="chatbox-title">Sitdown</span>
            <span className="sitdown-count">{everyone.length}</span>
            <ChevronDown size={14} className={`sitdown-chevron ${membersOpen ? "is-open" : ""}`} aria-hidden="true" />
          </button>
          {membersOpen && !minimized && (
            // Presses here mustn't start dragging the window (the header is the drag handle).
            <ul className="sitdown-members" aria-label="In this sitdown" onPointerDown={(e) => e.stopPropagation()}>
              {everyone.map((p) => (
                <li key={p.id} className="sitdown-member">
                  <span className="other-player-avatar other-player-avatar-friend" aria-hidden="true">
                    {PLAYER_AVATARS[p.id] ? <img src={PLAYER_AVATARS[p.id]} alt="" /> : initialsOf(p.name)}
                  </span>
                  <span className="sitdown-member-name">{p.name}</span>
                  {p.id === me.id && <span className="sitdown-member-tag">You</span>}
                  {isJailed(p) && <span className="sitdown-member-tag is-jailed">Jailed</span>}
                </li>
              ))}
            </ul>
          )}
        </span>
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
          <ChatLog messages={messages} />
          <ChatComposer onPost={post} value={draft} onChange={setDraft} />
        </>
      )}
    </div>
  );
}
