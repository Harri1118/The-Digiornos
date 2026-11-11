import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { Gavel, Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import { useGame } from "@/context/gameContext";
import { useOnline } from "@/online/onlineContext";
import type { Auction } from "@/online/api";
import { auctionLines, secondsLeft } from "@/online/auctionView";

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

type Props = {
  propertyId: number; // the property's BBL
  // Start at once (the /bid command).
  autoStart?: boolean;
  onClose: () => void;
};

// An online auction (tasks/contracts/economy.md §1): the owner starts it (always public: everyone in
// the game may bid and sees every bid); bids and passes arrive live (the snapshot is refetched on each
// `bid` / `auction` event); it closes at its end time (60 s), or once everyone has passed. The
// property is locked while it runs (on_auction). The server's messages (bid cap, too low…) are shown.
export default function OnlineAuctionWindow({ propertyId, autoStart, onClose }: Props) {
  const game = useGame();
  const online = useOnline()!;
  const property = game.getProperty(propertyId);
  const address = property?.address ?? `BBL ${propertyId}`;
  const drag = useDraggable<HTMLDivElement>();
  const [minimized, setMinimized] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [amount, setAmount] = useState("");
  const [now, setNow] = useState(Date.now());
  // The auction this window follows: the live one from the snapshot, or the last one it saw (closed).
  const live = online.auctions.find((a) => a.bbl === propertyId && a.status === "live");
  const [last, setLast] = useState<Auction | null>(null);
  useEffect(() => {
    if (live) setLast(live);
  }, [live]);
  // It closed (gone from the live list): fetch how it ended.
  const lastId = last?.id;
  const closedWhileOpen = !!last && !live && last.status === "live";
  useEffect(() => {
    if (!closedWhileOpen || !lastId) return;
    void online.auction.get(lastId).then((r) => r.ok && setLast(r.data));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [closedWhileOpen, lastId]);
  const auction = live ?? last;

  useEffect(() => {
    if (!live) return;
    const id = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(id);
  }, [live]);

  const logRef = useRef<HTMLDivElement>(null);
  const lines = auction ? auctionLines(auction, online.meId, (id) => game.getPlayer(id)?.name) : [];
  useEffect(() => {
    logRef.current?.scrollTo({ top: logRef.current.scrollHeight });
  }, [lines.length]);

  const mine = property?.owned_by === online.meId && !property?.foreclosed;
  const canStart = !live && mine && !property?.on_auction;
  const iSell = auction?.seller_player_id === online.meId;

  const result = (r: { ok: true; message: string } | { ok: false; error: string }) => {
    setError(r.ok ? null : r.error);
    setNotice(r.ok ? r.message : null);
  };
  const start = async () => {
    setBusy(true);
    const r = await online.auction.start(propertyId);
    setBusy(false);
    result(r);
    if (r.ok) setLast(r.data);
  };
  // /bid: start at once (once: StrictMode runs effects twice).
  const autoStarted = useRef(false);
  useEffect(() => {
    if (!autoStart || autoStarted.current || !canStart) return;
    autoStarted.current = true;
    void start();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoStart, canStart]);

  const bid = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (!auction) return;
    setBusy(true);
    const r = await online.auction.bid(auction.id, Number(amount));
    setBusy(false);
    result(r);
    if (r.ok) setAmount("");
  };
  const pass = async () => {
    if (!auction) return;
    setBusy(true);
    result(await online.auction.pass(auction.id));
    setBusy(false);
  };

  const left = live ? secondsLeft(live, now) : 0;

  return (
    <div className={`chatbox ${minimized ? "is-minimized" : ""}`} ref={drag.ref} style={drag.style} role="dialog" aria-label={`Auction for ${address}`}>
      <div className="chatbox-header chatbox-header-draggable" onPointerDown={drag.onPointerDown}>
        <span className="chatbox-title auction-title" title={address}>
          <Gavel size={14} aria-hidden="true" /> {address}
        </span>
        <span className="window-controls">
          <button type="button" className="icon-btn" onClick={() => setMinimized((m) => !m)} aria-label={minimized ? "Restore auction" : "Minimize auction"} title={minimized ? "Restore" : "Minimize"}>
            {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
          </button>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close auction" title="Close">
            <X size={16} aria-hidden="true" />
          </button>
        </span>
      </div>
      {!minimized && (
        <>
          <div className="auction-status">
            <span>
              {live ? (live.high_bid ? `High bid · ${live.high_bid.player_id === online.meId ? "you" : game.getPlayer(live.high_bid.player_id)?.name ?? "someone"}` : "No bids yet") : auction ? "Closed" : "Opening price"}
            </span>
            <span className="auction-status-value">
              {live && <span className="auction-timer" aria-label={`${left} seconds left`}>{clock(left)}</span>}
              {usd(live?.high_bid?.amount ?? auction?.final_amount ?? auction?.opening_price ?? property?.worth ?? 0)}
            </span>
          </div>

          <div className="chatbox-log" ref={logRef} role="log" aria-live="polite">
            {!auction && <div className="chatbox-msg chatbox-msg-bot">{canStart ? `Start a 60-second auction: everyone in the game can bid. Bidding opens at ${usd(property?.worth ?? 0)}.` : "No auction running for this property."}</div>}
            {lines.map((l) => (
              <div key={l.id} className={`chatbox-msg ${l.mine ? "chatbox-msg-user" : "chatbox-msg-bot"}`}>
                {l.text}
              </div>
            ))}
          </div>

          <div className="chatbox-input-area auction-controls">
            {canStart && (
              <button type="button" className="chatbox-send" disabled={busy} onClick={() => void start()}>
                Start
              </button>
            )}
            {live && iSell && <p className="auction-note">You're the seller. It closes in {clock(left)}.</p>}
            {live && !iSell && live.me.can_bid && (
              <form className="auction-bid" onSubmit={bid} noValidate>
                <input
                  type="number"
                  inputMode="numeric"
                  className="chatbox-input"
                  value={amount}
                  onChange={(e) => setAmount(e.target.value)}
                  placeholder={`${usd(live.min_bid ?? live.opening_price + 1)} or more`}
                  aria-label="Bid amount in dollars"
                  title={`You can bid up to ${usd(live.me.max_bid)}`}
                />
                <button type="submit" className="chatbox-send" disabled={busy || !amount}>
                  Bid
                </button>
                <button type="button" className="auction-pass" disabled={busy} onClick={() => void pass()}>
                  Pass
                </button>
              </form>
            )}
            {live && !iSell && !live.me.can_bid && (
              <p className="auction-note">
                {live.me.passed
                  ? "You passed on this auction."
                  : live.high_bid?.player_id === online.meId
                    ? "You're the high bidder."
                    : "You can't bid on this auction."}
              </p>
            )}
            {live && !iSell && live.me.can_bid && <p className="auction-cap">Up to {usd(live.me.max_bid)} (your cash plus your properties, minus your leading bids elsewhere).</p>}
            {notice && <p className="auction-ok" role="status">{notice}</p>}
            {error && <p className="auction-error" role="alert">{error}</p>}
          </div>
        </>
      )}
    </div>
  );
}
