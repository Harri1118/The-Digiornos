import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { Gavel, Maximize2, Minus, UserPlus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import type { Property } from "@/entities/property/property";
import { useGame } from "@/context/gameContext";
import { isJailed, type Visibility } from "@/game/rules";
import { byName } from "@/lib/names";

type Entry = {
  id: string;
  text: string;
  // Your own bids and notices show as "sent" bubbles; everything else as "received" ones.
  mine: boolean;
};

type AuctionBoxProps = {
  property: Property;
  // Start at once with this visibility (the /bid command) instead of waiting for Start.
  autoStart?: Visibility;
  onClose: () => void;
};

const AUCTION_SECONDS = 60;
const BID_CHANCE_PER_SECOND = 0.35; // how often a rival bids, on average
const INVITED_WEIGHT = 3;           // invited players are this many times likelier to bid

const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
const entry = (text: string, mine = false): Entry => ({ id: crypto.randomUUID(), text, mine });

type Top = { bidderId: string; amount: number } | null;

// Auction for one property: a floating, draggable window like ChatBox.
// - Your property (seller): pick public or private, Start, and the other players bid against each other
//   for AUCTION_SECONDS; the top bid then buys it (game/rules.ts settleAuction). Invite brings players in.
// - Someone else's (bidder): a bid box, Bid and Pass. Only reachable once other players can run auctions.
export default function AuctionBox({ property, autoStart, onClose }: AuctionBoxProps) {
  const game = useGame();
  // Timers read the latest game state through this, not the render they were created in.
  const gameRef = useRef(game);
  gameRef.current = game;
  // Fixed when the window opens: after a sale the property isn't yours, but this stays your auction.
  const [role] = useState<"seller" | "bidder">(() => (property.owned_by === game.me.id ? "seller" : "bidder"));
  const [minimized, setMinimized] = useState(false);
  const logRef = useRef<HTMLDivElement>(null);
  const drag = useDraggable<HTMLDivElement>();
  const [entries, setEntries] = useState<Entry[]>(() => [
    entry(
      role === "seller"
        ? `Choose public or private, then start the ${AUCTION_SECONDS}-second auction. Bidding opens at ${formatUSD(property.worth)}.`
        : `Bidding opens at ${formatUSD(property.worth)}.`,
    ),
  ]);
  const log = (text: string, mine = false) => setEntries((prev) => [...prev, entry(text, mine)]);

  // Keep the newest entry in view (also after restoring from minimized).
  useEffect(() => {
    const el = logRef.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
  }, [entries, minimized]);

  // ---- seller ----
  const [phase, setPhase] = useState<"setup" | "live" | "closed">("setup");
  const [visibility, setVisibility] = useState<Visibility>(autoStart ?? "public");
  const [secondsLeft, setSecondsLeft] = useState(AUCTION_SECONDS);
  const [top, setTop] = useState<Top>(null);
  const [error, setError] = useState<string | null>(null);
  const [invited, setInvited] = useState<Set<string>>(new Set()); // player ids
  const [inviteOpen, setInviteOpen] = useState(false);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  // The running auction, for the timer: top bid, each rival's secret top price, and when it ends.
  const live = useRef({ top: null as Top, maxes: new Map<string, number>(), endsAt: 0, opening: 0, visibility: "public" as Visibility, invited: new Set<string>() });

  const start = (vis: Visibility) => {
    const result = gameRef.current.actions.startAuction(property.id, vis);
    if (!result.ok) return setError(result.error);
    setError(null);
    // Each rival quietly decides what it's worth to them: 95%–145% of its worth.
    const maxes = new Map(gameRef.current.others.map((p) => [p.id, Math.round(property.worth * (0.95 + Math.random() * 0.5))]));
    live.current = { ...live.current, top: null, maxes, endsAt: Date.now() + AUCTION_SECONDS * 1000, opening: property.worth, visibility: vis };
    setVisibility(vis);
    setTop(null);
    setSecondsLeft(AUCTION_SECONDS);
    setPhase("live");
    log(`${vis === "private" ? "Private auction (sealed bids: only you see them)" : "Public auction"} started. Opening price ${formatUSD(property.worth)}.`, true);
  };

  // /bid starts the auction as soon as the window opens. The ref stops StrictMode's second effect run starting it twice.
  const autoStarted = useRef(false);
  useEffect(() => {
    if (!autoStart || autoStarted.current || role !== "seller" || phase !== "setup") return;
    autoStarted.current = true;
    start(autoStart);
  });

  // A rival who values it above the next bid, can afford it, and isn't in jail outbids the leader.
  const rivalBid = () => {
    const a = live.current;
    const next = Math.ceil(((a.top?.amount ?? a.opening) * (1.02 + Math.random() * 0.06)) / 100) * 100;
    const pool = gameRef.current.others.filter(
      (p) => p.id !== a.top?.bidderId && !isJailed(p) && p.balance >= next && (a.maxes.get(p.id) ?? 0) >= next,
    );
    if (pool.length === 0) return;
    const weights = pool.map((p) => (a.invited.has(p.id) ? INVITED_WEIGHT : 1));
    let roll = Math.random() * weights.reduce((x, y) => x + y, 0);
    const bidder = pool.find((_, i) => (roll -= weights[i]!) < 0) ?? pool.at(-1)!;
    a.top = { bidderId: bidder.id, amount: next };
    setTop(a.top);
    gameRef.current.actions.recordBid(property.id, bidder.id, next, a.visibility);
    log(`${bidder.name} bid ${formatUSD(next)}`);
  };

  const finish = () => {
    const a = live.current;
    const result = gameRef.current.actions.settleAuction(property.id, a.top?.bidderId ?? null, a.top?.amount ?? 0);
    log(result.ok ? result.message : result.error, true);
    setPhase("closed");
  };

  // The countdown. Keeps running while the window is minimized or closed (it stays mounted).
  useEffect(() => {
    if (phase !== "live") return;
    const timer = setInterval(() => {
      const left = Math.max(0, Math.ceil((live.current.endsAt - Date.now()) / 1000));
      setSecondsLeft(left);
      if (left === 0) {
        clearInterval(timer);
        finish();
      } else if (Math.random() < BID_CHANCE_PER_SECOND) {
        rivalBid();
      }
    }, 1000);
    return () => clearInterval(timer);
  }, [phase]);

  const sendInvites = () => {
    const names = [...picked].map((id) => game.getPlayer(id)?.name).filter(Boolean);
    const next = new Set([...invited, ...picked]);
    setInvited(next);
    live.current.invited = next;
    log(`Invite sent to ${names.join(", ")}.`, true);
    setPicked(new Set());
    setInviteOpen(false);
  };

  // ---- bidder ----
  const [highBid, setHighBid] = useState(property.worth);
  const [amount, setAmount] = useState("");
  const [passed, setPassed] = useState(false);
  const bid = Number(amount);
  const canBid = !passed && Number.isFinite(bid) && bid > highBid;

  // A <form> submit covers both the Bid button and Enter in the amount box.
  const handleBid = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!canBid) return;
    setHighBid(bid);
    log(`You bid ${formatUSD(bid)}`, true);
    setAmount("");
  };

  const handlePass = () => {
    setPassed(true);
    log("You passed.");
  };

  const topName = top ? game.getPlayer(top.bidderId)?.name : null;
  const stillMine = property.owned_by === game.me.id && !property.foreclosed;

  return (
    <div
      className={`chatbox ${minimized ? "is-minimized" : ""}`}
      ref={drag.ref}
      style={drag.style}
      role="dialog"
      aria-label={`Auction for ${property.address}`}
    >
      {/* The header is the drag handle (its buttons still click normally). */}
      <div className="chatbox-header chatbox-header-draggable" onPointerDown={drag.onPointerDown}>
        <span className="chatbox-title auction-title" title={property.address}>
          <Gavel size={14} aria-hidden="true" /> {property.address}
        </span>
        <span className="window-controls">
          {role === "seller" && phase !== "closed" && (
            <button
              type="button"
              className="salute-btn auction-invite-btn"
              onClick={() => setInviteOpen((o) => !o)}
              aria-expanded={inviteOpen}
              title="Invite players to bid"
            >
              <UserPlus size={14} aria-hidden="true" /> Invite
            </button>
          )}
          <button
            type="button"
            className="icon-btn"
            onClick={() => setMinimized((m) => !m)}
            aria-label={minimized ? "Restore auction" : "Minimize auction"}
            title={minimized ? "Restore" : "Minimize"}
          >
            {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
          </button>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close auction" title="Close">
            <X size={16} aria-hidden="true" />
          </button>
        </span>
      </div>
      {/* Minimized: only the header shows. Everything lives in state, and the countdown keeps going. */}
      {!minimized && (
        <>
          {role === "seller" ? (
            <div className="auction-status">
              <span>
                {phase === "setup" ? "Opening price" : phase === "live" ? (top ? `Top bid · ${topName}` : "No bids yet") : "Closed"}
                {phase !== "setup" && <span className="auction-visibility">{visibility === "private" ? "Private" : "Public"}</span>}
              </span>
              <span className="auction-status-value">
                {phase === "live" && <span className="auction-timer" aria-label={`${secondsLeft} seconds left`}>{clock(secondsLeft)}</span>}
                {formatUSD(top?.amount ?? property.worth)}
              </span>
            </div>
          ) : (
            <div className="auction-status">
              <span>Current bid</span>
              <span className="auction-status-value">{formatUSD(highBid)}</span>
            </div>
          )}

          {inviteOpen && (
            <div className="auction-invite">
              <ul className="invite-list">
                {byName(game.others).map((p) => {
                  const jailed = isJailed(p);
                  const already = invited.has(p.id);
                  return (
                    <li key={p.id}>
                      <label className={`invite-row ${jailed ? "is-jailed" : ""}`} title={jailed ? "In jail: can't bid" : undefined}>
                        <input
                          type="checkbox"
                          className="invite-checkbox"
                          checked={already || picked.has(p.id)}
                          disabled={jailed || already}
                          onChange={() =>
                            setPicked((prev) => {
                              const next = new Set(prev);
                              if (next.has(p.id)) next.delete(p.id);
                              else next.add(p.id);
                              return next;
                            })
                          }
                        />
                        <span className="invite-name">{p.name}</span>
                        <span className="invite-meta">{jailed ? "In jail" : already ? "Invited" : formatUSD(p.balance)}</span>
                      </label>
                    </li>
                  );
                })}
              </ul>
              <button type="button" className="chatbox-send" disabled={picked.size === 0} onClick={sendInvites}>
                Send invite{picked.size > 1 ? `s (${picked.size})` : ""}
              </button>
            </div>
          )}

          <div className="chatbox-log" ref={logRef} role="log" aria-live="polite">
            {entries.map((e) => (
              <div key={e.id} className={`chatbox-msg ${e.mine ? "chatbox-msg-user" : "chatbox-msg-bot"}`}>
                {e.text}
              </div>
            ))}
          </div>

          {role === "seller" ? (
            <div className="chatbox-input-area auction-controls">
              {phase === "setup" && (
                <>
                  <div className="auction-choice" role="radiogroup" aria-label="Who sees the bids">
                    {(["public", "private"] as const).map((v) => (
                      <button
                        key={v}
                        type="button"
                        role="radio"
                        aria-checked={visibility === v}
                        className={`auction-choice-btn ${visibility === v ? "is-active" : ""}`}
                        onClick={() => setVisibility(v)}
                        title={v === "public" ? "Everyone sees every bid" : "Sealed bids: bidders only see their own"}
                      >
                        {v === "public" ? "Public" : "Private"}
                      </button>
                    ))}
                  </div>
                  <button type="button" className="chatbox-send" onClick={() => start(visibility)}>
                    Start
                  </button>
                </>
              )}
              {phase === "live" && <p className="auction-note">You're the seller. Bids close in {clock(secondsLeft)}.</p>}
              {phase === "closed" && (
                stillMine ? (
                  <button type="button" className="chatbox-send" onClick={() => { setPhase("setup"); setTop(null); }}>
                    New auction
                  </button>
                ) : (
                  <p className="auction-note">Auction closed.</p>
                )
              )}
              {error && <p className="auction-error" role="status">{error}</p>}
            </div>
          ) : (
            // noValidate: our own rule (more than the current bid) decides; the browser's step/min checks
            // would otherwise silently block submits like $25,050.
            <form className="chatbox-input-area" onSubmit={handleBid} noValidate>
              <input
                type="number"
                inputMode="numeric"
                step={100}
                className="chatbox-input"
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
                placeholder={passed ? "You passed" : `More than ${formatUSD(highBid)}`}
                aria-label="Bid amount in dollars"
                disabled={passed}
              />
              <button type="submit" className="chatbox-send" disabled={!canBid}>
                Bid
              </button>
              <button type="button" className="auction-pass" onClick={handlePass} disabled={passed}>
                Pass
              </button>
            </form>
          )}
        </>
      )}
    </div>
  );
}
