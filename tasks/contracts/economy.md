# Contract: economy (auctions, penalties, income, start rules)

Owner: the economy backend worker. Plan: `tasks/realtime-social-plan.md` ("User decisions" 1, 3, 4, 7). Transport, envelope and audience semantics: `tasks/contracts/realtime.md`. The webapp worker builds against this file; any change goes through here first.

Conventions (same as today's routes):
- Auth: `Authorization: Bearer <session token>`. Errors are `{ "error": "<message>" }`.
- Money is whole dollars (`i64`). `usd()` formats like the webapp: `$12,340`, `-$1,200`.
- `{id}` is the game id, `{aid}` an auction id (UUID). Player ids are `game_player.id` (`players[].id` in the snapshot).
- **Shared errors on every action below** (checked in this order):

| status | message | when |
|---|---|---|
| 400 | serde / axum text | malformed body, bad UUID in the path |
| 401 | (auth's existing messages) | no/invalid token |
| 404 | `No such game.` | |
| 403 | `You're not in this game.` | |
| 409 | `The game hasn't started yet.` | game in the lobby |
| 409 | `The game is over.` | game ended, or its time is up but the loop hasn't ended it yet |
| 409 | `You're out of this game.` | the caller flipped or went out on debt |
| 404 | `No such auction.` | `{aid}` isn't an auction of this game |

Reads (`GET`) skip the three game-state 409s (an ended game can still be read until teardown).

---

## 1. Auctions

### Model
- **Public only** (the user, 2026-11-11: "Let's make it public only for now. No more private bids."). Anyone in the game may bid, except the seller, jailed players and players who are out. Every bid and pass is visible to everyone (events to the whole game) and every bid goes to the news. There are no invites and no private auctions.
  > Private (invite-only) auctions and the invite route were removed. The `auction_invite` table and the `auction.visibility` column stay in the schema, unused (every new auction is written `'public'`); no migration.
- **Opening price** = the property's worth when the auction starts (as in the webapp). The first bid must be **more than** the opening price; every later bid must be **more than the high bid** (strictly; no minimum step).
- **Duration**: `AUCTION_SECONDS = 60` from the start (`ends_at`), as in the webapp. No extension on late bids.
- **Pass**: a player says they're out of *this* auction. It's final: they can't bid on it again.
- **Closing** happens on whichever comes first:
  1. `ends_at` passes: the existing background tick (every 5 s) closes it, so it closes within ~5 s of `ends_at`. Bids at or after `ends_at` are refused.
  2. **Everyone has passed**: right after a pass, if every *eligible bidder* other than the current high bidder has passed, the auction closes in that same request. Eligible bidders: players in the game who aren't the seller, aren't jailed and aren't out. Only a pass triggers this (a bid never closes an auction early). If nobody is eligible, it just runs to `ends_at`.
  3. **The game ends** (time limit or last standing): live auctions are settled as they stand, in the same transaction, *before* the standings are computed.
- **Settlement** (one transaction):
  - High bid exists → `status = "sold"`. The winner pays `final_amount` (ledger `auction_purchase`, −amount), **even if that takes their balance below $0** (user decision 3). The seller gets it (ledger `auction_sale`, +amount). The property goes to the winner, and `on_auction` becomes false.
  - No bids → `status = "no_bids"`. The seller keeps it and `on_auction` becomes false; they may start a new auction.
  - `fell_through` stays in the schema's CHECK but is never written now (overdraw is allowed).
  - `in_debt_since` is updated for both sides (§2.4).
- **Bidding cap (anti-dumping)**: overdraw is allowed, but not without limit. Without a cap, a crewmate could bid $10M on a $500 house and hand the seller $10M. A bid may not exceed your **bidding power** = `balance + worth of the properties you own − your current high bids in other live auctions`. So the debt you can take on is bounded by what you could sell. This is the economy worker's addition; **the user should confirm it**.
- `on_auction` blocks sell, burn, transfer, invest (the user's call, 2026-11-11: no pumping a property mid-auction) and a second auction (`"<address> is up for auction until it closes."`). A DB partial unique index also allows only one live auction per property.
- Jail: a jailed player can't start an auction, bid or pass (`You're in jail: you can only buy, invest and sell.`).

### The `Auction` object (one shape everywhere: responses, snapshot, `get_auction`)
```jsonc
{
  "id": "uuid",
  "bbl": 3012340056,
  "address": "12 ELM STREET",       // looked up once at the start
  "seller_player_id": "uuid",
  "status": "live",                  // "live" | "sold" | "no_bids" | "cancelled" (the seller went out)
  "opening_price": 9780,
  "started_at": "2026-11-11T20:00:00Z",
  "ends_at": "2026-11-11T20:01:00Z",
  "high_bid": { "player_id": "uuid", "amount": 10500, "at": "…" },   // null with no bids
  "min_bid": 10501,                  // the smallest bid accepted now (high + 1, or opening + 1); null when not live
  "bid_count": 3,
  "bids": [{ "player_id": "uuid", "amount": 10500, "at": "…" }],     // newest first
  "passed_player_ids": ["uuid"],
  "winner_player_id": null,          // set when status = "sold"
  "final_amount": null,              // set when status = "sold"
  "me": {
    "passed": false,
    "can_bid": true,     // live, and not the seller/jailed/out/passed/high bidder
    "max_bid": 84000     // your bidding power now (see the cap); 0 if you can't bid at all
  }
}
```

### Endpoints
Every action response is `{ "message": string, "auction": Auction }` (the caller's view after the change). `start_auction` included: the new auction's `id`, `min_bid`, `ends_at`… are in it, same as `get_auction`.

#### `POST /games/{id}/auctions` → `201`
Starts an auction on a property you own. MCP: **`start_auction`**.
```json
{ "bbl": 3012340056 }
```
Always public. An optional `"visibility": "public"` is still accepted; `"private"` is refused (old clients get a clear error instead of an auction they didn't ask for). `invite_player_ids` is ignored.

| status | message |
|---|---|
| 404 | `<address> is no longer on the market (a market refresh took it off).` (a refresh removed it) / `<address> isn't in this game.` (`BBL <bbl>` when the parcel API has no address). Same 404 for buy / sell / burn / invest / transfer and status cards. |
| 409 | `<address> was foreclosed: it's off the market for good.` |
| 409 | `You don't own <address>.` |
| 409 | `<address> is up for auction until it closes.` |
| 409 | `You're in jail: you can only buy, invest and sell.` |
| 400 | `Auctions are public only: there are no private auctions.` (`"visibility": "private"`; REST only) |

`message`: `<address> is up for auction.`
News (`auction`): `<seller> put <address> up for auction.`

#### ~~`POST /games/{id}/auctions/{aid}/invites`~~ (removed 2026-11-11)
Gone with private auctions, along with the MCP tool `invite_to_auction` (the route now 404s).

#### `POST /games/{id}/auctions/{aid}/bids` → `200`
MCP: **`bid`**.
```json
{ "amount": 10500 }
```

| status | message |
|---|---|
| 400 | `Bid a whole number of dollars above $0.` (amount ≤ 0) |
| 409 | `The auction for <address> has closed.` (not live, or `now >= ends_at`) |
| 409 | `You can't bid on your own auction.` |
| 409 | `You're in jail: you can only buy, invest and sell.` |
| 409 | `You passed on this auction.` |
| 409 | `You're already the high bidder.` |
| 409 | `Bid more than <usd(high bid or opening price)>.` |
| 409 | `You can bid at most <usd(max_bid)>: your cash plus your properties' worth, minus your leading bids elsewhere.` |

`message`: `You bid <usd(amount)> on <address>.`
News (`auction`): `<bidder> bid <usd(amount)> on <address>.` (webapp `recordBid`).

#### `POST /games/{id}/auctions/{aid}/pass` → `200`
No body. MCP: **`pass_auction`**. It may close the auction (the response then shows `status` `sold` / `no_bids`).

| status | message |
|---|---|
| 409 | `The auction for <address> has closed.` |
| 409 | `You can't pass on your own auction.` |
| 409 | `You're in jail: you can only buy, invest and sell.` |
| 409 | `You already passed on this auction.` |
| 409 | `You're the high bidder: you can't pass.` |

`message`: `You passed on <address>.`, plus ` Everyone's passed: the auction is closed.` if it closed.

#### `GET /games/{id}/auctions/{aid}` → `200 Auction`
Works for closed auctions too, until teardown. MCP: **`get_auction`**.

### 1b. When a player goes out (Flip, or in debt past the debt limit, §2.4)
In the same transaction that sets `out_reason` (with its existing `out` news and `player` event):
- **Their properties go back on the market** as unowned listings (`owner_player_id = null`, `listed_at = now`), **upgrades intact** (worth, vested, uninsured, apy, health, burns unchanged). The market loop treats them like any other listing (they can be bought, or dropped at a refresh). Foreclosed ones stay foreclosed.
- **Their live auctions are cancelled** (`status = "cancelled"`, no money moves); the property is released with the rest.
- **Their bids in other live auctions are void** (kept with `voided_at`, never shown, never counted). The high bid falls back to the next valid bid (or none). The auction keeps running to its end.
- So an out player's net worth in the standings is their cash only.
- News (`market`): `<name>'s property went back on the market.` / `<name>'s <n> properties went back on the market.` (none if they owned nothing).
- Events: `auction` `{ action: "cancelled", … }`, `auction` `{ action: "bids_voided", … }` and `property` `{ market: { added: [bbl], removed: [] }, released_by }` (table in §4).

#### Settlement texts
- Sold: news (`sale`): `<winner> won <address> at auction for <usd>.` (webapp text)
- No bids: news (`auction`): `The auction for <address> closed with no bids.`
- If the winner went below $0, the debt news (§2.4) follows.

---

## 2. Penalties: debt that can actually happen

### 2.1 The rules
Both charges run **once per in-game hour** (every `seconds_per_game_hour` = 120 real seconds), on every player who isn't out (jailed players pay too). They apply to every property the player owns, including one on auction; foreclosed and market properties have no owner and pay nothing.
- **(a) Property tax** = `round(worth × TAX_RATE_PER_HOUR)` per property.
- **(b) Upkeep** = `(UPKEEP_BASE + UPKEEP_PER_BURN × burns) × (DISREPAIR_UPKEEP_MULTIPLIER if health = "burnt" else 1)` per property. `burns` is the property's lifetime burn count, so a buyer inherits a torched building's upkeep. Repairing it (Invest) drops the ×2 but not the burn component.
- **(c) Auction overdraw**: §1.

Charge times: hour *h* (h = 1, 2, …) is charged at `started_at + h × seconds_per_game_hour`, **if that's strictly before the time limit** (`ends_at`). That gives **4 charges in a 10-minute game** (at 2, 4, 6 and 8 min), 6 in 15, 9 in 20 and 14 in 30. Dev games (no limit) are charged every 2 minutes for as long as they run. A charge that comes due during a server restart is made on the next tick, never twice.

### 2.2 The constants (all in `game/rules.rs`)
| constant | value |
|---|---|
| `TAX_RATE_PER_HOUR` | `0.02` (2% of worth per in-game hour) |
| `UPKEEP_BASE` | `$50` per property per in-game hour |
| `UPKEEP_PER_BURN` | `$150` per past burn, per property per in-game hour |
| `DISREPAIR_UPKEEP_MULTIPLIER` | `2` (a property sitting burnt costs double) |
| `INCOME_INTERVAL` | `30` real seconds (§2b; not game hours) |
| `INCOME_RATE` | `0.01` (1% of the worth of each property you own, per payout) |
| `INCOME_MAX_CATCH_UP` | `3` (after a restart, at most this many missed payouts are made) |
| `AUCTION_SECONDS` | `60` |
| `MIN_PLAYERS_TO_START` | `2` |
| debt limit | `debt_limit(duration_minutes)` = **one third of the game's length** (10 min → 3 min 20 s, 15 → 5 min, 20 → 6 min 40 s, 30 → 10 min); dev games (no length) `DEV_DEBT_LIMIT` = 10 min. The one source for the game-over tick, the debt news, the snapshot's `penalties` and the MCP game guide (user decision, 2026-11-11). |

### 2.3 Why these numbers (measured, not guessed)
The data comes from the parcel API's DB (`locations.sqlite`, 856,160 parcels), ÷100 as the game scales prices, using the parcel API's own picker code:

| what | p10 | p25 | median | p75 | p90 | mean |
|---|---|---|---|---|---|---|
| **Market listing** (`generateRandomSet`: uniform over all parcels) | $6,010 | $7,550 | $9,780 | $13,820 | $24,860 | ~$12.9k (≤ $100k), but 2% of listings are > $100k |
| **Starting house** (`startingProperties`: cheapest class-1 within 1 mile; 240 simulated picks) | $308 | $617 | $960 | $1,630 | $2,020 | $1,230 |

Starting balance: $50k / **$100k** / $250k. The market gets 5–15 listings at the start (and whenever it is empty), then 2–6 every 20–40 s (at most 30 unsold at once; 1–2 unsold ones dropped each time), so there is always something to buy in a 10-minute game.

Per in-game hour, a property costs 2% of its worth + $50, i.e. ~2.5%/h on a median $9.8k listing (~$245). Scenarios, $100k start, no selling or burning (the worst case: passive holding):

| player | holdings | cash left | charge / h | in debt after | 10-min game (4 charges) | 30-min game (14 charges) |
|---|---|---|---|---|---|---|
| idle (only the start house) | $1.2k | $100k | ~$75 | never | −$300 | −$1.1k |
| careful (3 listings, half in cash) | ~$40k | ~$61k | ~$1.0k | never | −$4k | −$14k (still ~$47k cash) |
| typical aggressive bot (6 listings, 77%) | ~$78k | ~$23k | ~$1.9k | hour 12 (24 min) | fine | **in debt by minute 24** |
| over-extended (8 listings, all-in) | ~$95k | ~$5k | ~$2.3k | **hour 3 (6 min)** | in debt | in debt at 6 min, **out at 16 min** unless they sell |
| burn-cycler (4 properties, 3 burns each, sitting burnt) | small worth | varies | ~$4.0k upkeep alone | when payouts run dry | | upkeep eats ~$56k |

So the careful player never goes negative, and the over-extended one does. The fix is always the same: **sell** (1.3× worth, §2d) to get back above $0, so debt is a liquidity crunch, not a death sentence. That's the window the debt rule gives (a third of the game's length, §2.2). The rule of thumb for players: keep enough cash for the rest of the game's charges.
- Why 2% and not 3%: over a 30-min game, 2% × 14 = 28% of a property's worth, just under the 30% sell markup, so holding still beats nothing but loses to flipping. At 3% (42%), holding anything all game would be a guaranteed loss.
- Why a $50 flat base, not more: the starting house is worth ~$1k; at $200/h, upkeep alone would cost more than the house over a 30-min game.
- Why $150 per burn ×2 in Disrepair: a burn pays 1.2× insured worth (§2c; 1.6× before 2026-12-02) (≈ $11.7k on a median listing). Upkeep should make a scorched portfolio a real liability (~$1k/h per thrice-burnt, unrepaired property) without cancelling the burn payout itself.
- The scenarios scale with the $50k / $250k balances (the charges are proportional to what you hold).

### 2.4 `in_debt_since` (set and clear)
Every balance change goes through the same SQL: `in_debt_since = CASE WHEN balance < 0 THEN COALESCE(in_debt_since, now) ELSE NULL END`. That covers actions (as today), auction settlement (winner and seller) and the hourly charge (each player). The game-over tick puts out anyone with `in_debt_since <= now − debt_limit(game.duration_minutes)` (§2.2), with news (`out`) `<name> was in debt for <limit> and is out of the game.`
When a player goes from ≥ $0 to < $0 (any cause), news (`debt`): `<name> is in debt (<usd(balance)>): out of the game in <limit> unless they get back above $0.` `<limit>` reads like `3 minutes 20 seconds` / `10 minutes` (`rules::duration_text`).

### 2.5 The hourly charge's writes (one transaction per game-hour, restart-safe)
- `game.penalty_hours_charged` (new, default 0) is the last hour charged. The tick charges hours `penalty_hours_charged + 1 …` that are due, one transaction each, and bumps the counter in that same transaction. A crash before commit charges nothing, and the retry charges it once.
- Per player, `ledger_entry` rows: reason `tax` (−sum) and reason `upkeep` (−sum), with `game_hour = h` (new column). Zero amounts aren't written. A partial unique index on `(game_id, player_id, reason, game_hour)` makes a double charge impossible even if the logic slips.
- News (`tax`), one line per hour for the whole game: `Hour <h>: the city collected <usd(total)> in property tax and upkeep.` (none if the total is $0), plus a `debt` line per player who just went negative.
- Event `penalty` (below).

---

## 2b. Income (user decision, 2026-11-11: faster, more aggressive games)
- Every `INCOME_INTERVAL` = **30 real seconds** after the start (independent of `seconds_per_game_hour`), every player still in the game (not out; jailed players too) is paid `round(INCOME_RATE × Σ worth)` over the properties they own, **except burnt ones** (they earn again once repaired). Foreclosed and market properties have no owner. Investing raises worth, so investments pay back through income.
- Tick *n* is paid at `started_at + n × 30 s` if that's strictly before `ends_at` (19 payouts in a 10-minute game). Dev games are paid for as long as they run.
- Writes, one transaction per tick: `game.income_ticks_paid` (new, default 0) = the last tick paid, bumped in that transaction; per player with a payout > $0, a ledger row reason `income`, `game_hour = n` (the column holds the tick number here), under the same unique index as tax/upkeep, so a tick is never paid twice. `in_debt_since` is cleared if the payout brings the balance back to ≥ $0 (§2.4).
- Restarts: missed ticks are paid on the next loop tick (every 5 s), but at most the last `INCOME_MAX_CATCH_UP` (3) of them; older missed ticks are skipped for good.
- **No news** (it would flood the feed every 30 s). Event `player` `{ player_ids, income: { tick, payouts: [{ player_id, amount, balance }] } }` (the existing balance-changed event; clients refetch). No event when nobody was paid.

---

## 2c. Burn insurance (user decision, 2026-11-11: closes the invest → burn loop)
- **The exploit:** Invest spends $5,000 for +$6,250 of worth, Burn paid 1.6 × worth, investing repairs a burnt property, and neither has a cooldown: each $5k invested came back as $10k by burning, doubling your money every cycle.
- **The rule: investment since the last burn isn't insured.** Each property has `uninsured` (`game_property.uninsured bigint NOT NULL DEFAULT 0`, migration 38): every Invest adds `round(INVEST_STEP × INVEST_RETURN)` = $6,250; a burn (paid or foreclosed) resets it to 0. **Burn pays `round(BURN_MARKUP × max(0, worth − uninsured))`, `BURN_MARKUP` = 1.2** (1.6 until the 2026-12-02 rebalance, §2f). `vested` (lifetime total: Enhanced, renovations) is unchanged.
- Unchanged: a burnt property is still worth `BURNT_WORTH` (25%) of its whole worth; foreclosure and jail odds; investing still raises worth (+$1,250 net worth per $5k) and earns income (selling it: §2d).
- It's the property's: it stays when the property changes hands (sell → market → buy, auction, transfer, an out player's properties going back on the market), so a pumped property can't be handed to someone else to burn at full value.
- Example: a $10,000 lot, invest twice → worth $22,500, uninsured $12,500 → burn pays 1.2 × 10,000 = **$12,000**, worth → $5,625, uninsured → 0. Invest (repairs) → worth $11,875, uninsured $6,250 → its burner can't burn it again (§2f); a later owner's burn pays 1.2 × 5,625 = **$6,750**.
- `uninsured` is on every property in the snapshot (REST and MCP `get_game`); the webapp's "Burn (Collect Insurance)" quote uses the same formula (`burnPayout` in `webapp/src/game/rules.ts`).

---

## 2d. Sale markup (user decision, 2026-11-11: closes the invest → sell loop)
- **The exploit:** Sell paid 1.3 × worth, so investing $95k into one property (+$118,750 worth) and selling it turned $100k into ~$162k at once (+62% on everything invested). In a 12-agent test game every winner did exactly that.
- **The rule: the markup isn't paid on investment since the last burn.** Same `uninsured` column as §2c (no migration). **Sell pays `worth + round((SELL_MARKUP − 1) × max(0, worth − uninsured))`**: invested worth comes back at 1.0×, the rest at 1.3×. A never-invested property still sells for 1.3 × worth.
- Unchanged: the burn rule (§2c), the 3-minute buy/sell cooldown, income, and `uninsured`'s semantics (+$6,250 per invest, reset to 0 on a burn, stays with the property when it changes hands).
- Example: buy a $10,000 listing, invest twice → worth $22,500, uninsured $12,500 → sell pays 22,500 + 0.3 × 10,000 = **$25,500** (not $29,250). After a burn (uninsured 0) the markup applies to all of the burnt worth: $5,625 sells for **$7,313**.
- The webapp's "Sell" quote uses the same formula (`sellPrice` in `webapp/src/game/rules.ts`); the MCP guide and the `sell` tool say so.

---

## 2e. Insurance waiting period (user decision, 2026-11-11: closes the buy → burn loop)
- **The exploit:** in a live test game the winner bought a listing and burned it at once, four times. A fresh listing has `uninsured` 0, so the burn paid 1.6 × its worth, and the property stayed theirs at 25%: about +85% of the price per 3-minute buy cooldown.
- **The rule:** an owner can't burn a property until they've held it **`BURN_WAIT_GAME_HOURS` = 2 in-game hours** (`seconds_per_game_hour` each: 4 real minutes at the default 120 s; dev games use the same game-hour length). Checked after the jail and already-burnt checks.
- **`game_property.acquired_at timestamptz`** (migration 39; NULL = no owner) = when the current owner got it. Set on every change of owner: join (the join time, then) **game start** (`start_game` resets every owned property to the start, in the start's transaction: joins only happen in the lobby, so starting properties can be burned 2 game hours in), buy and transfer (`game::act`, whenever the owner changes), auction win (settlement; a seller who keeps it on no bids keeps their clock). Cleared on sell, foreclosure and going back on the market (out player). A burn and an invest keep it. The migration sets it to the game's start (or now, in the lobby) on properties already owned.
- **Refusal** (409, REST and MCP `burn`): `Insurance waiting period: you can burn <address> in <m:ss> (owners must hold a property 2 in-game hours first).` `m:ss` = real time left, rounded up to the second.
- **Snapshot** (REST and MCP `get_game`) and action results: every property has `acquired_at` and `burnable_at` (= `acquired_at` + 2 game hours; null with no owner). The webapp disables Burn with the same message and a live countdown (`burnWaitError` in `webapp/src/game/rules.ts`); offline dev games have no game hours, so their properties have no `burnable_at` and no wait.
- The MCP game guide and the `burn` tool description say so.

---

## 2f. Burn rebalance: 1.2× and one claim per ownership (lead's decision, 2026-12-02: public-launch backlog #5)
- **The exploits** (live agent games, despite §2c–2e): *buy-then-burn*: buy a listing at W, wait 2 game hours, burn for 1.6W and keep it at 25% (≈ +85% per cycle). *Repair-then-reburn*: after a burn, invest $5k (repairs it) and burn again at once: 1.6× the burnt worth for $5k, because the §2e wait only counts from acquisition.
- **The rules:** (1) `BURN_MARKUP` 1.6 → **1.2** on the insured worth (§2c formula unchanged; `BURNT_WORTH` stays 25%). (2) **One insurance claim per ownership:** once an owner has burnt a property, they can't burn it again while they own it, burnt or repaired. A change of owner resets it (buy, transfer, auction win, an out player's properties released to the market, sell → someone buys).
- **`game_property.insurance_claimed boolean NOT NULL DEFAULT false`** (migration 40). Set by a burn (`rules::burn`, paid or foreclosed); cleared in the same places `acquired_at` is set or cleared: `game::act` whenever the owner changes (buy, sell, transfer, foreclosure), auction settlement when the winner differs from the seller (a seller who keeps it on no bids keeps their claim), and the out-player release. Invariant: false whenever the property has no owner (so a foreclosed property reads false). Joins insert false; nothing can be burnt in the lobby, so `start_game` needs no reset. Games under way start at false (nothing recorded who burnt what).
- **Refusal** (409, REST and MCP `burn`): `You already claimed the insurance on <address>: it can't be burnt again while you own it.` **Order:** owned / not on auction → jail → **claimed** → already burnt → waiting period. Before "already burnt" (whose text says "invest to repair it first", which wouldn't help here); before the waiting period because it's permanent while the wait is temporary (and since a burn keeps `acquired_at`, the wait is always over by then anyway).
- **Snapshot** (REST and MCP `get_game`) and action results: every property has `insurance_claimed`. The webapp disables Burn with the same message (`insuranceClaimedError` in `webapp/src/game/rules.ts`, which mirrors the rule for offline dev games); its tooltip says "once while you own it". The MCP guide and `burn` tool say so.
- **The numbers** (W = price paid; ignoring income, tax and upkeep):
  - Buy W → wait 2 game hours → burn: cash **+0.2W** (1.2W − W) and a burnt asset worth 0.25W (sellable for 0.325W: total +0.525W after another trade cooldown). Before: +0.6W cash + the 0.25W asset. Buy → sell: +0.3W.
  - Repair-then-reburn by the same owner: **impossible.**
  - Ally chain (A burns, transfers the shell to B, B waits 2 game hours, repairs for $5k and burns, transfers back…): burn *k* pays 1.2 × 0.25^k × W for $5,000 + 2 game hours, so the whole chain is bounded by 1.2W × (1 + ¼ + 1/16 + …) = **1.6W**, and from the 4th burn each one risks foreclosure (50%). W = $100,000: A +$120,000; B (−$5,000 repair) +$30,000 → +$25,000; A again (−$5,000) +$9,376 → +$4,376; the 4th burn would pay $4,219 for $5,000 with a 50% foreclosure risk. A step only breaks even above W ≈ $16,667 × 4^(k−1), and a 10-minute game has 5 game hours, so at most two extra burns.
- Tests: `rules.rs` (1.2× payout, the claim with burnt/repaired/jailed), `tests/insurance_claim.rs` (same owner refused after a repair; transfer, sale → buy, auction win give a fresh claim after the new owner's wait; no-bids keeps it; out-player release and foreclosure clear it), `tests/burn_insurance.rs`, `webapp/src/game/rules.test.ts`, `rightSidePanel.test.tsx`.

---

## 3. Start rules

### `POST /games/{id}/start` (existing route): new error
| status | message |
|---|---|
| 409 | `A game needs at least 2 players to start; nobody has joined yet.` |
| 409 | `A game needs at least 2 players to start; only 1 has joined.` |

Agents count as players. This replaces `Nobody has joined this game yet.` It applies to dev games too (online dev games; the webapp's local DEV mode is unaffected). Checked after the host and lobby checks (403 `Only the host can start the game.`, 409 `This game has already started.`).

### `POST /games/{id}/join` (existing route): new error
| status | message |
|---|---|
| 409 | `<Character name> is already in this game: register as another character to join.` |

Enforced by a DB unique index on `game_player (game_id, character) WHERE character IS NOT NULL` (humans have no character and never clash). A join race that loses the index gets the same 409. MCP `join_game` returns the same text.

---

## 4. Events (`game_event`)
The envelope and the audience semantics are in `tasks/contracts/realtime.md`. Every auction event goes to the whole game (audience NULL): auctions are public only.

| type | payload | audience | when |
|---|---|---|---|
| `auction` | `{ action: "started", auction_id, bbl, seller_player_id, opening_price, ends_at }` | NULL (everyone) | start |
| `bid` | `{ auction_id, bbl, player_id, amount, at }` | NULL | each bid |
| `auction` | `{ action: "passed", auction_id, bbl, player_id }` | NULL | each pass |
| `auction` | `{ action: "closed", auction_id, bbl, seller_player_id, status: "sold" \| "no_bids", winner_player_id, final_amount }` | NULL | settlement (timer, all passed, game end) |
| `auction` | `{ action: "cancelled", auction_id, bbl, seller_player_id, reason: "seller_out" }` | NULL | the seller went out (§1b) |
| `auction` | `{ action: "bids_voided", auction_id, bbl, player_id, high_bid: { player_id, amount, at } \| null }` | NULL | a bidder went out (§1b) |
| `property` | `{ market: { added: [bbl], removed: [] }, released_by: player_id }` | NULL | an out player's properties went back on the market (§1b) |
| `property` | `{ bbl, owner_player_id, on_auction }` | NULL | start (`on_auction: true`) and settlement |
| `player` | `{ player_ids: [seller, winner] }` | NULL | settlement (balances changed) |
| `penalty` | `{ hour, total, charges: [{ player_id, tax, upkeep, balance, in_debt_since }] }` | NULL (balances are already public in the snapshot) | each hourly charge |
| `player` | `{ player_ids, income: { tick, payouts: [{ player_id, amount, balance }] } }` | NULL | each income payout (§2b) |
| `news` | `{ id, kind, text }` (existing) | NULL | every news line above |

New news kinds: **`tax`**, **`debt`** (auction lines use the existing `auction` / `sale`). New event type: **`penalty`**. New ledger reasons: **`tax`**, **`upkeep`**.
Client handling: `bid` / `auction` update the auction window directly. `property`, `player` and `penalty` → a debounced snapshot refetch (the auction's `closed` too, to pick up ownership).

---

## 5. Snapshot additions (`GET /games/{id}`, MCP `get_game`)
```jsonc
{
  // … existing fields …
  "auctions": [Auction],              // every LIVE auction in the game
  "penalties": {
    "tax_rate_per_hour": 0.02,
    "upkeep_base_per_hour": 50,
    "upkeep_per_burn_per_hour": 150,
    "disrepair_upkeep_multiplier": 2,
    "charged_through_hour": 3,        // last in-game hour charged (0 = none yet)
    "next_charge_hour": 4,
    "next_charge_at": "2026-…Z",      // null in the lobby, after the end, or when the next hour falls at/after the time limit
    "my_next_tax": 1820,              // what you'd pay at the next charge, at your current holdings
    "my_next_upkeep": 400,
    "debt_limit_seconds": 200,        // debt_limit(): a third of the game (200 in a 10-minute game; 600 in dev games)
    "my_out_at": null                 // in_debt_since + debt_limit_seconds while you're in debt
  },
  "income": {                         // §2b
    "interval_seconds": 30,
    "rate": 0.01,
    "paid_through_tick": 7,           // last tick paid (0 = none yet)
    "next_at": "2026-…Z",             // started_at + (paid_through_tick + 1) × 30 s; null in the lobby, after the end, or at/after the time limit
    "my_next_amount": 820             // what you'd get at the next payout, at your current holdings (0 if you're out)
  }
}
```
Per-property figures: the client computes them with the formulas in §2.1 (`worth`, `burns` and `health` are already on `properties[]`).

---

## 6. MCP tools (same service functions as the routes; the parity test maps them)
| route | tool | arguments (+ optional `session_token` as today) |
|---|---|---|
| `POST /games/{id}/auctions` | `start_auction` | `game_id, bbl` |
| `POST /games/{id}/auctions/{aid}/bids` | `bid` | `game_id, auction_id, amount` |
| `POST /games/{id}/auctions/{aid}/pass` | `pass_auction` | `game_id, auction_id` |
| `GET /games/{id}/auctions/{aid}` | `get_auction` | `game_id, auction_id` |

Results are the same JSON as REST. Errors carry the same message text. The MCP game guide gains a short section on auctions (60 s, public, the bid cap, passing) and the hourly charges (keep cash for them; sell to get out of debt).

---

## 7. Migrations (numbers 20–22 of the economy's 20–24)
- **20 `economy`**: `game.penalty_hours_charged int NOT NULL DEFAULT 0`; `ledger_entry.game_hour int` + the partial unique index; ledger reason CHECK + `tax`, `upkeep`; `news_item.kind` CHECK + `tax`, `debt`; `game_event.type` CHECK + `penalty`; `auction_pass (auction_id, player_id, at, PK (auction_id, player_id))`; `auction.started_at timestamptz NOT NULL DEFAULT now()`; a partial unique index `auction (game_id, bbl) WHERE status = 'live'`.
- **21 `unique_character`**: in existing games, a later duplicate `(game_id, character)` gets `character = NULL` (it shows the account's username), so the index builds on a live DB. Then the partial unique index.

- **22 `out_players`**: `auction.status` CHECK + `cancelled`; `bid.voided_at timestamptz`; and `game_event.type` CHECK rebuilt with realtime's `presence` (20 had rewritten it without it).
- Also in 20: `auction.address text` (the street address, stored at the start).
- **40 `insurance_claimed`**: `game_property.insurance_claimed boolean NOT NULL DEFAULT false` (§2f).
- **39 `burn_wait`**: `game_property.acquired_at timestamptz` (§2e), backfilled to the game's start on owned properties.
- **38 `burn_insurance`**: `game_property.uninsured bigint NOT NULL DEFAULT 0` (§2c; also excluded from the sale markup, §2d).
- **37 `income`**: `game.income_ticks_paid int NOT NULL DEFAULT 0`; `ledger_entry_reason_check` + `income` (keeps every earlier reason).

**Coordination (shared CHECK lists):** `news_item_kind_check`, `game_event_type_check` and `ledger_entry_reason_check` are redefined with DROP + ADD. Any later migration that redefines them (Social 25–29) **must keep** `tax`, `debt` (news), `penalty` (events), `tax`, `upkeep`, `income` (ledger), plus realtime's `presence`. A test (`tests/db.rs`) inserts every value, so a dropped one fails loudly.

## 8. Notes for the user
1. ~~In a 10-minute game, debt can't put anyone out.~~ **Decided (2026-11-11):** the debt limit is a third of the game's length (3 min 20 s in a 10-minute game), 10 min in dev games (§2.2).
2. The **bidding cap** (§1) is my addition, to stop crewmates dumping unlimited money through a rigged auction.
3. ~~Private = invite-only.~~ **Decided (2026-11-11):** auctions are public only; private auctions and invites are gone.
4. Live auctions are **settled when the game ends**, before the standings.
5. Upkeep follows the building's **burn history**, so buying a torched building costs more to keep.
6. Existing tests that start 1-player games get a second player (the new start rule).
