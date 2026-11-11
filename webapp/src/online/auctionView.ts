import type { Auction } from "./api";

// What an auction window shows, from the server's Auction object (tasks/contracts/economy.md §1):
// the bids oldest first, who passed, and how it ended. Pure (tested in auctionView.test.ts).

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

export type AuctionLine = { id: string; text: string; mine: boolean };

export function auctionLines(a: Auction, meId: string, nameOf: (playerId: string) => string | undefined): AuctionLine[] {
  const who = (id: string) => (id === meId ? "You" : nameOf(id) ?? "Someone");
  const lines: AuctionLine[] = [
    { id: "open", text: `${a.visibility === "private" ? "Private (invite-only)" : "Public"} auction. Bidding opens at ${usd(a.opening_price)}.`, mine: a.seller_player_id === meId },
  ];
  if (a.sealed) lines.push({ id: "sealed", text: "Invite-only: the bids are hidden from players who weren't invited.", mine: false });
  if (a.invited_player_ids.length) {
    lines.push({ id: "invited", text: `Invited: ${a.invited_player_ids.map(who).join(", ")}.`, mine: a.seller_player_id === meId });
  }
  for (const b of [...a.bids].reverse()) {
    lines.push({ id: `bid-${b.player_id}-${b.amount}`, text: `${who(b.player_id)} bid ${usd(b.amount)}.`, mine: b.player_id === meId });
  }
  if (a.passed_player_ids.length) {
    lines.push({ id: "passed", text: `Passed: ${a.passed_player_ids.map(who).join(", ")}.`, mine: false });
  }
  const result = auctionResult(a, meId, nameOf);
  if (result) lines.push({ id: "result", text: result, mine: false });
  return lines;
}

// How it ended (null while live).
export function auctionResult(a: Auction, meId: string, nameOf: (playerId: string) => string | undefined): string | null {
  switch (a.status) {
    case "live":
      return null;
    case "sold": {
      const winner = a.winner_player_id === meId ? "you" : nameOf(a.winner_player_id ?? "") ?? "someone";
      return `Sold to ${winner} for ${usd(a.final_amount ?? 0)}.`;
    }
    case "no_bids":
      return a.seller_player_id === meId ? "No bids: you keep it." : "Closed with no bids.";
    case "cancelled":
      return "Cancelled: the seller is out of the game.";
  }
}

// Seconds left until it closes (0 once it's due; the server closes it within ~5 s).
export const secondsLeft = (a: Auction, now: number) => Math.max(0, Math.ceil((Date.parse(a.ends_at) - now) / 1000));
