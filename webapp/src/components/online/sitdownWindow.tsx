import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, LogOut, Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import { useGame } from "@/context/gameContext";
import { useOnline } from "@/online/onlineContext";
import type { Sitdown } from "@/online/api";
import { channelKey, type Channel } from "@/online/social";
import { toChatMessages } from "@/online/chatView";
import { byName } from "@/lib/names";
import ChatComposer, { ChatLog, chatMessage, type ChatMessage } from "../ui/chatComposer";
import { AvatarContent } from "../playerAvatar";
import { useUiActions } from "@/context/uiActions";

const STATUS_LABEL: Record<Sitdown["members"][number]["status"], string> = { joined: "In", invited: "Asked", declined: "Declined", left: "Left" };

type Props = {
  sitdown: Sitdown;
  visible: boolean;
  // Hide the window (it reopens from the Requests / its next message); the sitdown goes on.
  onHide: () => void;
};

// An online sitdown's group chat (tasks/contracts/social.md §3): the members and their answers, the
// messages (with "X has joined / left the sit-down." lines), Salute for the caller (ends it for
// everyone, messages deleted) and Leave for the others.
export default function OnlineSitdownWindow({ sitdown, visible, onHide }: Props) {
  const game = useGame();
  const online = useOnline()!;
  const { openPlayerStats } = useUiActions();
  const channel = useMemo<Channel>(() => ({ kind: "sitdown", sitdownId: sitdown.id }), [sitdown.id]);
  const key = channelKey(channel);
  const isCaller = sitdown.caller_player_id === online.meId;
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);
  const [draft, setDraft] = useState("");
  const [local, setLocal] = useState<ChatMessage[]>([]);
  const [membersOpen, setMembersOpen] = useState(false);
  const membersRef = useRef<HTMLSpanElement>(null);
  const nameOf = (id: string) => game.getPlayer(id)?.name;
  const members = byName(sitdown.members.map((m) => ({ ...m, name: nameOf(m.player_id) ?? "Someone" })));
  const inIt = members.filter((m) => m.status === "joined");
  const title = byName(inIt.filter((m) => m.player_id !== online.meId)).map((m) => m.name).join(", ");

  const shown = visible && !minimized;
  useEffect(() => {
    online.setOpen(channel, shown);
    return () => online.setOpen(channel, false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown, key]);
  const loaded = key in online.social.older;
  useEffect(() => {
    if (!loaded) void online.loadHistory(channel);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loaded, key]);

  // Close the members dropdown on an outside click or Escape.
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

  const messages = useMemo(
    () => [...toChatMessages(online.social.messages[key] ?? [], online.meId, nameOf, true), ...local],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [online.social.messages, key, online.meId, game.players, local],
  );
  const say = (text: string, tone: "error" | "ok" = "error") => setLocal((l) => [...l, chatMessage({ kind: "system", tone, visibility: "you", text })]);

  const post = async (message: ChatMessage) => {
    if (message.kind === "system" || message.kind === "notice") return setLocal((l) => [...l, message]);
    const r = message.kind === "sticker" ? await online.sitdown.send(sitdown.id, "sticker", message.emoji) : await online.sitdown.send(sitdown.id, "text", message.text);
    if (!r.ok) say(r.error);
  };
  const end = async () => {
    const r = isCaller ? await online.sitdown.salute(sitdown.id) : await online.sitdown.leave(sitdown.id);
    if (!r.ok) say(r.error);
  };

  return (
    <div className={`chatbox ${minimized ? "is-minimized" : ""}`} ref={drag.ref} style={drag.style} role="dialog" aria-label={`Sitdown with ${title || "nobody yet"}`}>
      <div className="chatbox-header chatbox-header-draggable" onPointerDown={drag.onPointerDown}>
        <span className="sitdown-members-wrap" ref={membersRef}>
          <button type="button" className="sitdown-title-btn" onClick={() => setMembersOpen((o) => !o)} aria-haspopup="true" aria-expanded={membersOpen} title={title}>
            <span className="chatbox-title">Sitdown</span>
            <span className="sitdown-count">{inIt.length}</span>
            <ChevronDown size={14} className={`sitdown-chevron ${membersOpen ? "is-open" : ""}`} aria-hidden="true" />
          </button>
          {membersOpen && !minimized && (
            <ul className="sitdown-members" aria-label="In this sitdown" onPointerDown={(e) => e.stopPropagation()}>
              {members.map((m) => {
                const player = game.getPlayer(m.player_id);
                return (
                  <li key={m.player_id} className={`sitdown-member is-${m.status}`}>
                    {/* Avatar + name: opens their stats */}
                    <button type="button" className="sitdown-member-open" disabled={!player} onClick={() => openPlayerStats(m.player_id)} title="Show stats" aria-label={`Show ${m.name}'s stats`}>
                      <span className="other-player-avatar other-player-avatar-friend" aria-hidden="true">
                        {player && <AvatarContent player={player} />}
                      </span>
                      <span className="sitdown-member-name">{m.name}</span>
                    </button>
                    {m.player_id === online.meId && <span className="sitdown-member-tag">You</span>}
                    {m.player_id === sitdown.caller_player_id && <span className="sitdown-member-tag">Called it</span>}
                    {m.status !== "joined" && <span className="sitdown-member-tag is-status">{STATUS_LABEL[m.status]}</span>}
                  </li>
                );
              })}
            </ul>
          )}
        </span>
        <span className="window-controls">
          <button type="button" className="icon-btn" onClick={() => setMinimized((m) => !m)} aria-label={minimized ? "Restore sitdown" : "Minimize sitdown"} title={minimized ? "Restore" : "Minimize"}>
            {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
          </button>
          {isCaller ? (
            <button type="button" className="salute-btn" onClick={() => void end()} title="End the sitdown for everyone (its messages are deleted)">
              Salute
            </button>
          ) : (
            <button type="button" className="salute-btn" onClick={() => void end()} title="Leave this sitdown">
              <LogOut size={13} aria-hidden="true" /> Leave
            </button>
          )}
          <button type="button" className="icon-btn" onClick={onHide} aria-label="Hide sitdown" title="Hide (it goes on)">
            <X size={16} aria-hidden="true" />
          </button>
        </span>
      </div>
      {!minimized && (
        <>
          {online.social.older[key] && (
            <button type="button" className="chat-older" onClick={() => void online.loadHistory(channel, true)}>
              Load older messages
            </button>
          )}
          <ChatLog messages={messages} />
          <ChatComposer onPost={(m) => void post(m)} value={draft} onChange={setDraft} channel={channel} />
        </>
      )}
    </div>
  );
}
