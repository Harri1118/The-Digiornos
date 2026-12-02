import { useEffect, useMemo, useState, type SubmitEvent } from "react";
import { Maximize2, Minus, Send, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import { useGame } from "@/context/gameContext";
import { useOnline } from "@/online/onlineContext";
import { channelKey, dmLog, type Channel } from "@/online/social";
import { toChatMessages } from "@/online/chatView";
import ChatComposer, { ChatLog, chatMessage, type ChatMessage } from "../ui/chatComposer";
import { AvatarContent } from "../playerAvatar";
import { useUiActions } from "@/context/uiActions";

const PITCH_MAX = 140;
// A declined player may ask again this long after the decline (the server's rule).
const REASK_MS = 10_000;

type Props = {
  playerId: string;
  // On screen (not closed or minimized): its messages count as read.
  visible: boolean;
  onClose: () => void;
};

// An online DM with one player (tasks/contracts/social.md §2). First contact is a request with a short
// pitch; the other player accepts (then it's a normal chat, both ways, with its history) or declines
// (then either can ask again: the declined one after 10 s). Messages, requests and answers arrive live.
export default function OnlineDmWindow({ playerId, visible, onClose }: Props) {
  const game = useGame();
  const online = useOnline()!;
  const { openPlayerStats } = useUiActions();
  const other = game.getPlayer(playerId);
  const name = other?.name ?? "this player";
  const channel = useMemo<Channel>(() => ({ kind: "dm", playerId }), [playerId]);
  const key = channelKey(channel);
  const thread = online.social.threads[playerId];
  const accepted = thread?.status === "accepted";
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);
  const [draft, setDraft] = useState("");
  // Command results and send errors: only on this screen.
  const [local, setLocal] = useState<ChatMessage[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Read while on screen.
  const shown = visible && !minimized;
  useEffect(() => {
    online.setOpen(channel, shown);
    return () => online.setOpen(channel, false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown, key]);

  // The newest page of history, once the thread is open both ways. A failed load says so (with Retry)
  // instead of leaving the window blank.
  const loaded = key in online.social.older;
  const [loadError, setLoadError] = useState<string | null>(null);
  useEffect(() => {
    if (!accepted || loaded || loadError) return;
    let current = true;
    void online.loadHistory(channel).then((r) => {
      if (current && !r.ok) setLoadError(r.error);
    });
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accepted, loaded, loadError, key]);

  const serverMessages = online.social.messages[key];
  const messages = useMemo(() => {
    // The pitch first (at the time of the request), then everything sent since.
    const server = toChatMessages(dmLog(thread, serverMessages ?? []), online.meId, (id) => game.getPlayer(id)?.name, false);
    // Until the history is in: a line saying so, never a blank window.
    const status: ChatMessage[] = loaded ? [] : [{ id: "dm-status", kind: "notice", text: loadError ? `Couldn't load the messages: ${loadError}` : "Loading messages…" }];
    // Local lines (command results) go after the server's, in the order they happened.
    return [...server, ...status, ...local];
  }, [thread, serverMessages, loaded, loadError, online.meId, game, local]);

  const post = async (message: ChatMessage) => {
    if (message.kind === "system" || message.kind === "notice") return setLocal((l) => [...l, message]);
    const r = message.kind === "sticker" ? await online.dm.send(playerId, "sticker", message.emoji) : await online.dm.send(playerId, "text", message.text);
    if (!r.ok) setLocal((l) => [...l, chatMessage({ kind: "system", tone: "error", visibility: "you", text: r.error })]);
  };

  const answer = async (a: "accept" | "decline") => {
    setBusy(true);
    const r = await online.dm.answer(playerId, a);
    setBusy(false);
    setError(r.ok ? null : r.error);
  };

  // Which state the conversation is in (null: no thread yet).
  const iAsked = thread?.requested_by === online.meId;
  let body: React.ReactNode;
  if (accepted) {
    body = (
      <>
        {online.social.older[key] && (
          <button type="button" className="chat-older" onClick={() => void online.loadHistory(channel, true)}>
            Load older messages
          </button>
        )}
        {loadError && (
          <button type="button" className="chat-older" onClick={() => setLoadError(null)}>
            Retry
          </button>
        )}
        <ChatLog messages={messages} empty="Say something to start the conversation." />
        <ChatComposer onPost={(m) => void post(m)} value={draft} onChange={setDraft} channel={channel} />
      </>
    );
  } else if (thread?.status === "requested" && !iAsked) {
    body = (
      <div className="dm-gate">
        <p className="dm-gate-text">
          <strong>{name}</strong> wants to talk business:
        </p>
        <blockquote className="dm-pitch">{thread.pitch}</blockquote>
        <div className="dm-gate-actions">
          <button type="button" className="chatbox-send" disabled={busy} onClick={() => void answer("accept")}>
            Accept
          </button>
          <button type="button" className="auction-pass" disabled={busy} onClick={() => void answer("decline")}>
            Decline
          </button>
        </div>
        {error && <p className="auction-error" role="alert">{error}</p>}
      </div>
    );
  } else if (thread?.status === "requested") {
    body = (
      <div className="dm-gate">
        <p className="dm-gate-text">Waiting for {name} to accept your request.</p>
        <blockquote className="dm-pitch">{thread.pitch}</blockquote>
      </div>
    );
  } else {
    body = <RequestForm playerId={playerId} name={name} declinedAt={thread?.status === "declined" ? thread.answered_at : null} theyDeclined={thread?.status === "declined" && iAsked} />;
  }

  return (
    <div className={`chatbox ${minimized ? "is-minimized" : ""}`} ref={drag.ref} style={drag.style} role="dialog" aria-label={`Chat with ${name}`}>
      <div className="chatbox-header chatbox-header-draggable" onPointerDown={drag.onPointerDown}>
        <span className="chatbox-person">
          {other && (
            <button
              type="button"
              className="avatar-btn other-player-avatar other-player-avatar-opponent chatbox-person-avatar"
              aria-label={`Show ${name}'s stats`}
              title="Show stats"
              onClick={() => openPlayerStats(other.id)}
            >
              <AvatarContent player={other} />
            </button>
          )}
          <span className="chatbox-title">{name}</span>
        </span>
        <span className="window-controls">
          <button type="button" className="icon-btn" onClick={() => setMinimized((m) => !m)} aria-label={minimized ? "Restore chat" : "Minimize chat"} title={minimized ? "Restore" : "Minimize"}>
            {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
          </button>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close chat" title="Close">
            <X size={16} aria-hidden="true" />
          </button>
        </span>
      </div>
      {!minimized && body}
    </div>
  );
}

// In the pitch box, Enter sends (as in the chat composer); Shift+Enter is a newline, and Enter while
// an IME is composing (e.g. picking a Japanese word) stays with the IME.
export const enterSends = (e: { key: string; shiftKey: boolean; isComposing?: boolean }) =>
  e.key === "Enter" && !e.shiftKey && !e.isComposing;

// First contact, or asking again after a decline: a short pitch. After their decline the server
// allows a new request 10 s later; the button counts down meanwhile.
function RequestForm({ playerId, name, declinedAt, theyDeclined }: { playerId: string; name: string; declinedAt: string | null; theyDeclined: boolean }) {
  const online = useOnline()!;
  const [pitch, setPitch] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const waitUntil = theyDeclined && declinedAt ? Date.parse(declinedAt) + REASK_MS : 0;
  const [now, setNow] = useState(Date.now());
  const wait = Math.max(0, Math.ceil((waitUntil - now) / 1000));
  useEffect(() => {
    if (!wait) return;
    const id = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(id);
  }, [wait]);
  const trimmed = pitch.trim();
  const canSend = !busy && !!trimmed && wait === 0;

  const submit = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    setBusy(true);
    const r = await online.dm.request(playerId, trimmed);
    setBusy(false);
    if (r.ok) setPitch("");
    setError(r.ok ? null : r.error);
  };

  return (
    <form className="dm-gate" onSubmit={submit}>
      <p className="dm-gate-text">
        {declinedAt
          ? theyDeclined
            ? `${name} turned you down. You can ask again with a new pitch.`
            : `You turned ${name} down. Ask them yourself to talk.`
          : `You haven't talked to ${name} yet. Send a DM request with a short pitch: what's the business?`}
      </p>
      <textarea
        className="dm-pitch-input"
        value={pitch}
        onChange={(e) => setPitch(e.target.value)}
        placeholder="Got a proposition about the Bada Bing."
        aria-label="Pitch"
        rows={3}
        maxLength={PITCH_MAX}
        onKeyDown={(e) => {
          if (!enterSends({ key: e.key, shiftKey: e.shiftKey, isComposing: e.nativeEvent.isComposing })) return;
          e.preventDefault();
          if (canSend) e.currentTarget.form?.requestSubmit();
        }}
      />
      <div className="dm-gate-actions">
        <span className="menu-hint">{trimmed.length}/{PITCH_MAX}</span>
        <button type="submit" className="chatbox-send" disabled={!canSend}>
          <Send size={14} aria-hidden="true" /> {wait > 0 ? `Ask again in ${wait} s` : "Send request"}
        </button>
      </div>
      {error && <p className="auction-error" role="alert">{error}</p>}
    </form>
  );
}
