import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { Gavel, Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import type { Property } from "@/entities/property/property";

type Entry = {
  id: string;
  text: string;
  // Your own bids show as "sent" bubbles; notices (opening price, passing) as "received" ones.
  mine: boolean;
};

type AuctionBoxProps = {
  property: Property;
  onClose: () => void;
};

const formatUSD = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// Auction for one property: a floating, draggable window like ChatBox, with a bid box, Bid and Pass.
export default function AuctionBox({ property, onClose }: AuctionBoxProps) {
  const [highBid, setHighBid] = useState(property.worth);
  const [entries, setEntries] = useState<Entry[]>([
    { id: "open", text: `Bidding opens at ${formatUSD(property.worth)}.`, mine: false },
  ]);
  const [amount, setAmount] = useState("");
  const [passed, setPassed] = useState(false);
  const [minimized, setMinimized] = useState(false);
  const logRef = useRef<HTMLDivElement>(null);
  const drag = useDraggable<HTMLDivElement>();

  // Keep the newest entry in view (also after restoring from minimized).
  useEffect(() => {
    const log = logRef.current;
    if (log) log.scrollTo({ top: log.scrollHeight, behavior: "smooth" });
  }, [entries, minimized]);

  const bid = Number(amount);
  const canBid = !passed && Number.isFinite(bid) && bid > highBid;

  // A <form> submit covers both the Bid button and Enter in the amount box.
  const handleBid = (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!canBid) return;
    setHighBid(bid);
    setEntries((prev) => [...prev, { id: crypto.randomUUID(), text: `You bid ${formatUSD(bid)}`, mine: true }]);
    setAmount("");
  };

  const handlePass = () => {
    setPassed(true);
    setEntries((prev) => [...prev, { id: crypto.randomUUID(), text: "You passed.", mine: false }]);
  };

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
      {/* Minimized: only the header shows. Bids and the typed amount live in state, so nothing is lost. */}
      {!minimized && (
        <>
          <div className="auction-status">
            <span>Current bid</span>
            <span className="auction-status-value">{formatUSD(highBid)}</span>
          </div>
          <div className="chatbox-log" ref={logRef} role="log" aria-live="polite">
            {entries.map((entry) => (
              <div key={entry.id} className={`chatbox-msg ${entry.mine ? "chatbox-msg-user" : "chatbox-msg-bot"}`}>
                {entry.text}
              </div>
            ))}
          </div>
          {/* noValidate: our own rule (more than the current bid) decides; the browser's step/min checks
              would otherwise silently block submits like $25,050. */}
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
        </>
      )}
    </div>
  );
}
