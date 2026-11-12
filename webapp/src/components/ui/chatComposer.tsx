import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent, type SubmitEvent } from "react";
import { SendHorizontal } from "lucide-react";
import { useGame, type ActionResult } from "@/context/gameContext";
import { useUiActions } from "@/context/uiActions";
import { useOnline } from "@/online/onlineContext";
import type { Channel } from "@/online/social";
import {
  bidError,
  HELP_CARD,
  parseCommand,
  statusCard,
  STICKER_TRIGGER,
  suggest,
  type Card,
  type Command,
  type CommandContext,
} from "@/game/commands";

// Shared by the direct chat (ChatBox) and the sitdown chat (GroupChatBox): the message type, the
// message log, and the input area with chat commands ("/…", see game/commands.ts) and stickers.

export type ChatMessage = { id: string; sender?: string } & (
  // `mine`: sent by the current player (right, blue bubble); otherwise by someone else in the chat.
  | { kind: "text"; mine: boolean; text: string }
  | { kind: "sticker"; mine: boolean; emoji: string }
  // A command's result. "you": only the current player sees it; "chat": posted for everyone in this chat
  // (a shared /status card; `mine` false = someone else shared it, shown on their side with their name).
  | { kind: "system"; tone: "ok" | "error" | "info"; visibility: "you" | "chat"; text?: string; card?: Card; mine?: boolean }
  // A line across the chat, not from anyone (online sitdowns: "Silvio Dante has joined the sit-down.").
  | { kind: "notice"; text: string }
);

// Builds a message with a fresh id (callers give everything else).
export function chatMessage(message: DistributiveOmit<ChatMessage, "id">): ChatMessage {
  return { id: crypto.randomUUID(), ...message } as ChatMessage;
}
type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;

// Themed sticker set: six per row in the picker.
const STICKERS = [
  ["🍝", "Spaghetti"], ["🤌", "Pinched fingers"], ["💰", "Money bag"], ["💸", "Money with wings"],
  ["🏠", "House"], ["🔥", "Fire"], ["🍷", "Wine"], ["🐟", "Fish"],
  ["🦆", "Duck"], ["🍕", "Pizza"], ["🃏", "Joker"], ["👑", "Crown"],
  ["😎", "Sunglasses"], ["🙏", "Folded hands"], ["🤐", "Zipped mouth"], ["🕴️", "Levitating suit"],
  ["🎩", "Top hat"], ["🚔", "Police car"], ["🎲", "Dice"], ["🧀", "Cheese"],
  ["💼", "Briefcase"], ["🤝", "Handshake"], ["🌹", "Rose"], ["🥂", "Cheers"],
] as const;
const STICKER_COLUMNS = 6;
// ":sticker" as the whole input or its last word (case-insensitive).
const STICKER_AT_END = new RegExp(`(^|\\s)${STICKER_TRIGGER}$`, "i");

function CardView({ card }: { card: Card }) {
  return (
    <div className={`chat-card ${card.stacked ? "chat-card-stacked" : ""}`}>
      <div className="chat-card-title">{card.title}</div>
      <dl className="chat-card-rows">
        {card.rows.map((row) => (
          <div key={row.label} className="chat-card-row">
            <dt>{row.label}</dt>
            <dd className={row.alert ? "chat-card-alert" : undefined}>{row.value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

// The message list. Keeps the newest message in view (also after restoring a minimized window, which
// remounts it). Scrolls only the list, never the page or sidebar around it. `empty`: a muted line
// while there are no messages.
export function ChatLog({ messages, empty }: { messages: ChatMessage[]; empty?: string }) {
  const logRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const log = logRef.current;
    if (log) log.scrollTo({ top: log.scrollHeight, behavior: "smooth" });
  }, [messages]);

  return (
    <div className="chatbox-log" ref={logRef} role="log" aria-live="polite">
      {messages.length === 0 && empty && <p className="chat-empty">{empty}</p>}
      {messages.map((msg) => {
        if (msg.kind === "notice") {
          return (
            <p key={msg.id} className="chat-notice">
              {msg.text}
            </p>
          );
        }
        if (msg.kind === "system") {
          const shared = msg.visibility === "chat";
          const theirs = shared && msg.mine === false;
          return (
            <div key={msg.id} className={`chat-system chat-system-${msg.tone} ${shared ? "chat-system-shared" : ""} ${theirs ? "is-theirs" : ""}`}>
              {theirs && msg.sender && <span className="chatbox-sender">{msg.sender}</span>}
              {msg.text && <p className="chat-system-text">{msg.text}</p>}
              {msg.card && <CardView card={msg.card} />}
              <span className="chat-system-note">{shared ? "Shared with the chat" : "Only you can see this"}</span>
            </div>
          );
        }
        const side = msg.mine ? "chatbox-msg-user" : "chatbox-msg-bot";
        if (msg.kind === "sticker") {
          return (
            <div key={msg.id} className={`chat-sticker ${msg.mine ? "chat-sticker-mine" : ""}`}>
              {msg.sender && <span className="chatbox-sender">{msg.sender}</span>}
              <span className="chat-sticker-emoji" role="img" aria-label={`Sticker ${msg.emoji}`}>{msg.emoji}</span>
            </div>
          );
        }
        return (
          <div key={msg.id} className={`chatbox-msg ${side}`}>
            {msg.sender && <span className="chatbox-sender">{msg.sender}</span>}
            {msg.text}
          </div>
        );
      })}
    </div>
  );
}

type ChatComposerProps = {
  // Adds a message to this chat: the user's text and stickers, and command results (system messages).
  // Online, the window sends text and stickers to the server (they come back as messages).
  onPost: (message: ChatMessage) => void;
  // Online: which chat this is (a DM or a sitdown): /status cards come from the server, and `all`
  // shares them into this chat.
  channel?: Channel;
  // The draft lives in the window, so it survives minimizing (which unmounts the composer).
  value: string;
  onChange: (value: string) => void;
};

// The input area: plain text is sent as a message; "/command …" runs a command (results only in this
// chat, never echoed as text); ":sticker" opens the sticker picker.
export default function ChatComposer({ onPost, value, onChange: setValue, channel }: ChatComposerProps) {
  const online = useOnline();
  const { me, others, properties, actions, over } = useGame();
  const ui = useUiActions();
  const ctx = useMemo<CommandContext>(() => ({ me, others, properties, over: !!over }), [me, others, properties, over]);
  const [rawHighlight, setHighlight] = useState(0);
  // Esc closes the popup for exactly this text; typing reopens it.
  const [dismissedFor, setDismissedFor] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const popupRef = useRef<HTMLDivElement>(null);
  const popupId = useId();

  const suggestions = useMemo(() => (value.startsWith("/") ? suggest(value, ctx) : []), [value, ctx]);
  const dismissed = dismissedFor === value;
  const stickersOpen = !dismissed && !value.startsWith("/") && STICKER_AT_END.test(value);
  const listOpen = !dismissed && suggestions.length > 0;
  const optionCount = listOpen ? suggestions.length : stickersOpen ? STICKERS.length : 0;
  // The list can shrink under the highlight (e.g. a property sold elsewhere), so keep it in range.
  const highlight = Math.min(rawHighlight, Math.max(0, optionCount - 1));
  const optionId = (i: number) => `${popupId}-option-${i}`;

  // Keep the highlighted option visible inside the popup (without scrolling anything around it).
  useEffect(() => {
    const popup = popupRef.current;
    const option = popup?.querySelector<HTMLElement>(`[data-index="${highlight}"]`);
    if (!popup || !option) return;
    if (option.offsetTop < popup.scrollTop) popup.scrollTop = option.offsetTop;
    else if (option.offsetTop + option.offsetHeight > popup.scrollTop + popup.clientHeight)
      popup.scrollTop = option.offsetTop + option.offsetHeight - popup.clientHeight;
  }, [highlight, optionCount]);

  // The draft as it is now (a command's server call may finish after the user typed on).
  const latestValue = useRef(value);
  latestValue.current = value;

  const edit = (next: string) => {
    setValue(next);
    setHighlight(0);
    inputRef.current?.focus();
  };

  const system = (tone: "ok" | "error" | "info", content: { text?: string; card?: Card }, visibility: "you" | "chat" = "you") =>
    onPost(chatMessage({ kind: "system", tone, visibility, ...content }));
  const report = (result: ActionResult) =>
    result.ok ? system("ok", { text: result.message }) : system("error", { text: result.error });

  // Runs a parsed command. Resolves to false when it was refused (so the input keeps the text to fix).
  // Async: the trades are server calls in online games.
  const run = async (command: Command): Promise<boolean> => {
    switch (command.name) {
      case "help":
        system("info", { card: HELP_CARD });
        return true;
      case "status": {
        if (!online || !channel) {
          system("info", { card: statusCard(command.target, ctx) }, command.all ? "chat" : "you");
          return true;
        }
        // Online the server builds the card; shared ones come back as a chat message for everyone.
        const target = command.target.kind === "player" ? { player_id: command.target.player.id } : { bbl: command.target.property.id };
        const r = await online.statusCard(target, command.all ? channel : undefined);
        if (!r.ok) {
          system("error", { text: r.error });
          return false;
        }
        if (!command.all) system("info", { card: r.data.card });
        return true;
      }
      case "dm":
        ui.openChat(command.player.name);
        system("ok", { text: `Opened a chat with ${command.player.name}.` });
        return true;
      case "bid": {
        const error = bidError(ctx, command.property);
        if (error) {
          system("error", { text: error });
          return false;
        }
        // The auction window starts it (and posts it to the news).
        ui.openAuction(command.property.id, true);
        system("ok", { text: `Opening an auction for ${command.property.address}.` });
        return true;
      }
      case "sitdown": {
        const result = await ui.startSitdown(command.players);
        report(result);
        return result.ok;
      }
      case "transfer": {
        const result = await actions.transfer(command.property.id, command.to.id);
        report(result);
        return result.ok;
      }
      case "buy":
      case "sell":
      case "burn": {
        const result = await actions[command.name](command.property.id);
        report(result);
        return result.ok;
      }
    }
  };

  const pickSuggestion = (i: number) => {
    const s = suggestions[i];
    if (s) edit(s.value);
  };

  const sendSticker = (i: number) => {
    const sticker = STICKERS[i];
    if (!sticker) return;
    onPost(chatMessage({ kind: "sticker", mine: true, emoji: sticker[0] }));
    // Drop ":sticker" and keep anything typed before it.
    edit(value.replace(STICKER_AT_END, "$1").trimEnd());
  };

  // A <form> submit covers both the Send button and Enter in the input (when no popup is open).
  const handleSubmit = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    const text = value.trim();
    if (!text) return;
    if (stickersOpen) return sendSticker(highlight);
    if (text.startsWith("/")) {
      const parsed = parseCommand(text, ctx);
      const done = parsed.ok ? await run(parsed.command) : (system("error", { text: parsed.error }), false);
      // Only clear what's still the same command (the user may have typed on while a server call ran).
      if (done && latestValue.current.trim() === text) edit("");
      return;
    }
    onPost(chatMessage({ kind: "text", mine: true, text }));
    edit("");
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (!listOpen && !stickersOpen) return;
    const move = (delta: number) => {
      e.preventDefault();
      setHighlight((h) => (h + delta + optionCount) % optionCount);
    };
    switch (e.key) {
      case "ArrowDown":
        return move(stickersOpen ? STICKER_COLUMNS : 1);
      case "ArrowUp":
        return move(stickersOpen ? -STICKER_COLUMNS : -1);
      case "ArrowRight":
        if (stickersOpen) move(1);
        return;
      case "ArrowLeft":
        if (stickersOpen) move(-1);
        return;
      case "Tab":
        if (!listOpen) return;
        e.preventDefault();
        return pickSuggestion(highlight);
      case "Enter":
        e.preventDefault();
        return listOpen ? pickSuggestion(highlight) : sendSticker(highlight);
      case "Escape":
        // Only closes the popup (not the window around it).
        e.preventDefault();
        e.stopPropagation();
        setDismissedFor(value);
        return;
    }
  };

  // Clicking an option must not take focus from the input.
  const keepFocus = (e: MouseEvent) => e.preventDefault();

  return (
    <div className="chat-composer">
      {listOpen && (
        <div className="chat-popup chat-suggestions" id={popupId} role="listbox" aria-label="Command suggestions" ref={popupRef}>
          {suggestions.map((s, i) => (
            <div
              key={s.value}
              id={optionId(i)}
              data-index={i}
              role="option"
              aria-selected={i === highlight}
              className={`chat-suggestion ${i === highlight ? "is-active" : ""}`}
              onMouseDown={keepFocus}
              onMouseEnter={() => setHighlight(i)}
              onClick={() => pickSuggestion(i)}
            >
              <span className="chat-suggestion-label">{s.label}</span>
              {s.detail && <span className="chat-suggestion-detail">{s.detail}</span>}
              {(s.kind === "property" || s.kind === "player") && (
                <span className={`chat-suggestion-kind chat-suggestion-kind-${s.kind}`}>{s.kind === "property" ? "Property" : "Player"}</span>
              )}
            </div>
          ))}
        </div>
      )}
      {stickersOpen && (
        <div className="chat-popup chat-stickers" id={popupId} role="listbox" aria-label="Stickers" ref={popupRef}>
          {STICKERS.map(([emoji, name], i) => (
            <div
              key={emoji}
              id={optionId(i)}
              data-index={i}
              role="option"
              aria-selected={i === highlight}
              aria-label={name}
              title={name}
              className={`chat-sticker-option ${i === highlight ? "is-active" : ""}`}
              onMouseDown={keepFocus}
              onMouseEnter={() => setHighlight(i)}
              onClick={() => sendSticker(i)}
            >
              {emoji}
            </div>
          ))}
        </div>
      )}
      <form className="chatbox-input-area" onSubmit={handleSubmit}>
        <input
          ref={inputRef}
          type="text"
          className="chatbox-input"
          value={value}
          onChange={(e) => {
            setValue(e.target.value);
            setHighlight(0);
          }}
          onKeyDown={handleKeyDown}
          placeholder="Type a message, / for commands"
          aria-label="Message"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={listOpen || stickersOpen}
          aria-controls={listOpen || stickersOpen ? popupId : undefined}
          aria-activedescendant={listOpen || stickersOpen ? optionId(highlight) : undefined}
        />
        <button type="submit" className="chatbox-send" disabled={!value.trim()}>
          <SendHorizontal size={16} aria-hidden="true" /> Send
        </button>
      </form>
    </div>
  );
}
