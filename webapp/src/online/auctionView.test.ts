import { expect, test } from "bun:test";
import type { Auction } from "./api";
import { auctionLines, auctionResult, secondsLeft } from "./auctionView";

const names: Record<string, string> = { me: "Carmela", sil: "Silvio Dante", paulie: "Paulie Walnuts" };
const nameOf = (id: string) => names[id];
const auction = (extra: Partial<Auction> = {}): Auction => ({
  id: "a1", bbl: 1, address: "12 ELM ST", seller_player_id: "me", status: "live", opening_price: 9_780,
  started_at: "2026-11-11T20:00:00Z", ends_at: "2026-11-11T20:01:00Z", high_bid: null, min_bid: 9_781, bid_count: 0,
  bids: [], passed_player_ids: [], winner_player_id: null, final_amount: null,
  me: { passed: false, can_bid: false, max_bid: 0 }, ...extra,
});

test("live auction: opening line, bids oldest first (mine marked), passes", () => {
  const a = auction({
    bids: [{ player_id: "me", amount: 11_000, at: "2" }, { player_id: "sil", amount: 10_500, at: "1" }],
    passed_player_ids: ["paulie"],
  });
  expect(auctionLines(a, "me", nameOf).map((l) => l.text)).toEqual([
    "Auction started. Bidding opens at $9,780.",
    "Silvio Dante bid $10,500.",
    "You bid $11,000.",
    "Passed: Paulie Walnuts.",
  ]);
  expect(auctionLines(a, "me", nameOf).find((l) => l.text === "You bid $11,000.")!.mine).toBe(true);
});

test("results: sold (to me / someone), no bids (seller / others), cancelled", () => {
  expect(auctionResult(auction(), "me", nameOf)).toBeNull();
  expect(auctionResult(auction({ status: "sold", winner_player_id: "sil", final_amount: 12_000 }), "me", nameOf)).toBe("Sold to Silvio Dante for $12,000.");
  expect(auctionResult(auction({ status: "sold", winner_player_id: "me", final_amount: 12_000, seller_player_id: "sil" }), "me", nameOf)).toBe("Sold to you for $12,000.");
  expect(auctionResult(auction({ status: "no_bids" }), "me", nameOf)).toBe("No bids: you keep it.");
  expect(auctionResult(auction({ status: "no_bids", seller_player_id: "sil" }), "me", nameOf)).toBe("Closed with no bids.");
  expect(auctionResult(auction({ status: "cancelled" }), "me", nameOf)).toBe("Cancelled: the seller is out of the game.");
});

test("secondsLeft counts down to 0", () => {
  const a = auction();
  expect(secondsLeft(a, Date.parse("2026-11-11T20:00:30Z"))).toBe(30);
  expect(secondsLeft(a, Date.parse("2026-11-11T20:00:59.2Z"))).toBe(1);
  expect(secondsLeft(a, Date.parse("2026-11-11T20:02:00Z"))).toBe(0);
});
