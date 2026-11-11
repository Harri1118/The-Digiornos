# Contract: economy (auctions, penalties, start rules)

Owner: the economy backend worker. Plan: `tasks/realtime-social-plan.md` ("User decisions" 1, 3, 4, 7). Transport, envelope and audience semantics: `tasks/contracts/realtime.md`. The webapp worker builds against this file; any change goes through here first.

Conventions (same as today's routes):
- Auth: `Authorization: Bearer <session token>`. Errors are `{ "error": "<message>" }`.
- Money is whole dollars (`i64`). `usd()` formats like the webapp: `$12,340`, `-$1,200`.
- `{id}` is the game id, `{aid}` an auction id (UUID). Player ids are `game_player.id` (`players[].id` in the snapshot).
- **Shared errors on every action below** (checked in this order):

| status | message | when |
|---|---|---|
| 400 | serde / axum text | malformed body, bad UUID in the path, unknown `visibility` |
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
- **Public**: anyone in the game may bid, except the seller, jailed players and players who are out. Invites are just a nudge (the invitee gets an event). Every bid is visible to everyone and goes to the news.
- **Private**: **invite-only**. Only invited players may bid. **Members** = the seller + the invitees. Bids, passes and the invite list are visible to members only (event audience = members). Non-members see that the auction exists (property `on_auction`, visibility, end time), never the bids. Only the start and the result go to the news.
  > This follows the brief ("private bids visible to the auction's members"). It's not a sealed-bid auction: members see each other's bids. The rules note §5 says "sealed: bidders see only their own"; the brief wins.
- **Opening price** = the property's worth when the auction starts (as in the webapp). The first bid must be **more than** the opening price; every later bid must be **more than the high bid** (strictly; no minimum step).
- **Duration**: `AUCTION_SECONDS = 60` from the start (`ends_at`), as in the webapp. No extension on late bids.
- **Pass**: a player says they're out of *this* auction. It's final: they can't bid on it again.
- **Closing** happens on whichever comes first:
  1. `ends_at` passes: the existing background tick (every 5 s) closes it, so it closes within ~5 s of `ends_at`. Bids at or after `ends_at` are refused.
  2. **Everyone has passed**: right after a pass, if every *eligible bidder* other than the current high bidder has passed, the auction closes in that same request. Eligible bidders: players in the game who aren't the seller, aren't jailed and aren't out; in a private auction, only the invitees among them. Only a pass triggers this (a bid never closes an auction early). If nobody is eligible, it just runs to `ends_at`.
  3. **The game ends** (time limit or last standing): live auctions are settled as they stand, in the same transaction, *before* the standings are computed.
- **Settlement** (one transaction):
  - High bid exists → `status = "sold"`. The winner pays `final_amount` (ledger `auction_purchase`, −amount), **even if that takes their balance below $0** (user decision 3). The seller gets it (ledger `auction_sale`, +amount). The property goes to the winner, and `on_auction` becomes false.
  - No bids → `status = "no_bids"`. The seller keeps it and `on_auction` becomes false; they may start a new auction.
  - `fell_through` stays in the schema's CHECK but is never written now (overdraw is allowed).
  - `in_debt_since` is updated for both sides (§2.4).
- **Bidding cap (anti-dumping)**: overdraw is allowed, but not without limit. Without a cap, a crewmate could bid $10M on a $500 house and hand the seller $10M. A bid may not exceed your **bidding power** = `balance + worth of the properties you own − your current high bids in other live auctions`. So the debt you can take on is bounded by what you could sell. This is the economy worker's addition; **the user should confirm it**.
- `on_auction` already blocks sell, burn, transfer and a second auction (`"<address> is up for auction until it closes."`). Invest stays allowed. A DB partial unique index also allows only one live auction per property.
- Jail: a jailed player can't start an auction, invite, bid or pass (`You're in jail: you can only buy, invest and sell.`).

### The `Auction` object (one shape everywhere: responses, snapshot, `get_auction`)
```jsonc
{
  "id": "uuid",
  "bbl": 3012340056,
  "address": "12 ELM STREET",       // looked up once at the start
  "seller_player_id": "uuid",
  "visibility": "public",            // "public" | "private"
  "status": "live",                  // "live" | "sold" | "no_bids" | "cancelled" (the seller went out)
  "opening_price": 9780,
  "started_at": "2026-11-11T20:00:00Z",
  "ends_at": "2026-11-11T20:01:00Z",
  "sealed": false,                   // true = a private auction you're not a member of: the fields marked † are hidden
  "high_bid": { "player_id": "uuid", "amount": 10500, "at": "…" },   // † null when sealed or no bids
  "min_bid": 10501,                  // † the smallest bid accepted now (high + 1, or opening + 1); null when sealed or not live
  "bid_count": 3,                    // † null when sealed
  "bids": [{ "player_id": "uuid", "amount": 10500, "at": "…" }],     // † newest first; [] when sealed
  "invited_player_ids": ["uuid"],    // † [] when sealed
  "passed_player_ids": ["uuid"],     // † [] when sealed
  "winner_player_id": null,          // set when status = "sold" (public knowledge, also when sealed)
  "final_amount": null,              // set when status = "sold" (public knowledge)
  "me": {
    "member": true,      // the seller or an invitee (public auctions: everyone counts as a member)
    "invited": false,
    "passed": false,
    "can_bid": true,     // live, not the seller/jailed/out/passed/high bidder, and (public or invited)
    "max_bid": 84000     // your bidding power now (see the cap); 0 if you can't bid at all
  }
}
```

### Endpoints
Every action response is `{ "message": string, "auction": Auction }` (the caller's view after the change).

#### `POST /games/{id}/auctions` → `201`
Starts an auction on a property you own. MCP: **`start_auction`**.
```json
{ "bbl": 3012340056, "visibility": "public", "invite_player_ids": ["uuid"] }
```
`invite_player_ids` is optional (default `[]`) and follows the invite rules below. Private auctions may start with no invitees and invite later.

| status | message |
|---|---|
| 404 | `That property doesn't exist.` |
| 409 | `<address> was foreclosed: it's off the market for good.` |
| 409 | `You don't own <address>.` |
| 409 | `<address> is up for auction until it closes.` |
| 409 | `You're in jail: you can only buy, invest and sell.` |
| + the invite errors below |

`message`: `<address> is up for public auction.` / `<address> is up for private auction.` (webapp text).
News (`auction`): `<seller> put <address> up for a public auction.` / `… up for a private auction.`

#### `POST /games/{id}/auctions/{aid}/invites` → `200`
Seller only; while the auction is live. MCP: **`invite_to_auction`**.
```json
{ "player_ids": ["uuid", "uuid"] }
```
Inviting someone already invited is a no-op (no error, no event for them).

| status | message |
|---|---|
| 400 | `Pick at least one player to invite.` (empty list) |
| 409 | `Only the seller can invite players.` |
| 409 | `The auction for <address> has closed.` |
| 409 | `You're in jail: you can only buy, invest and sell.` |
| 409 | `Pick players in this game to invite.` (an id isn't a player of this game, or is the seller) |
| 409 | `<name> is out of the game.` |
| 409 | `<name> is in jail and can't bid.` / `<a>, <b> are in jail and can't bid.` |

`message`: `Invite sent to <name>.` / `Invites sent to <a> and <b>.` / `Invites sent to <a>, <b> and <c>.` (new invitees only; `Already invited.` if none were new).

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
| 409 | `This auction is invite-only: you weren't invited.` |
| 409 | `You passed on this auction.` |
| 409 | `You're already the high bidder.` |
| 409 | `Bid more than <usd(high bid or opening price)>.` |
| 409 | `You can bid at most <usd(max_bid)>: your cash plus your properties' worth, minus your leading bids elsewhere.` |

`message`: `You bid <usd(amount)> on <address>.`
News (public only, `auction`): `<bidder> bid <usd(amount)> on <address>.` (webapp `recordBid`).

#### `POST /games/{id}/auctions/{aid}/pass` → `200`
No body. MCP: **`pass_auction`**. It may close the auction (the response then shows `status` `sold` / `no_bids`).

| status | message |
|---|---|
| 409 | `The auction for <address> has closed.` |
| 409 | `You can't pass on your own auction.` |
| 409 | `You're in jail: you can only buy, invest and sell.` |
| 409 | `This auction is invite-only: you weren't invited.` |
| 409 | `You already passed on this auction.` |
| 409 | `You're the high bidder: you can't pass.` |

`message`: `You passed on <address>.`, plus ` Everyone's passed: the auction is closed.` if it closed.

#### `GET /games/{id}/auctions/{aid}` → `200 Auction`
Members-only fields are hidden from non-members (`sealed: true`). Works for closed auctions too, until teardown. MCP: **`get_auction`**.

### 1b. When a player goes out (Flip, or over 10 minutes in debt)
In the same transaction that sets `out_reason` (with its existing `out` news and `player` event):
- **Their properties go back on the market** as unowned listings (`owner_player_id = null`, `listed_at = now`), **upgrades intact** (worth, vested, apy, health, burns unchanged). The market loop treats them like any other listing (they can be bought, or dropped at a refresh). Foreclosed ones stay foreclosed.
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
| `AUCTION_SECONDS` | `60` |
| `MIN_PLAYERS_TO_START` | `2` |
| debt limit | `DEBT_LIMIT` = 10 min, unchanged (it lives in `game/game_over.rs`; `rules.rs` re-exports it) |

### 2.3 Why these numbers (measured, not guessed)
The data comes from the parcel API's DB (`locations.sqlite`, 856,160 parcels), ÷100 as the game scales prices, using the parcel API's own picker code:

| what | p10 | p25 | median | p75 | p90 | mean |
|---|---|---|---|---|---|---|
| **Market listing** (`generateRandomSet`: uniform over all parcels) | $6,010 | $7,550 | $9,780 | $13,820 | $24,860 | ~$12.9k (≤ $100k), but 2% of listings are > $100k |
| **Starting house** (`startingProperties`: cheapest class-1 within 1 mile; 240 simulated picks) | $308 | $617 | $960 | $1,630 | $2,020 | $1,230 |

Starting balance: $50k / **$100k** / $250k. The market gets 5–15 listings at the start and every 10–15 min. So a $100k player can hold roughly 1 (start) + 0–8 listings.

Per in-game hour, a property costs 2% of its worth + $50, i.e. ~2.5%/h on a median $9.8k listing (~$245). Scenarios, $100k start, no selling or burning (the worst case: passive holding):

| player | holdings | cash left | charge / h | in debt after | 10-min game (4 charges) | 30-min game (14 charges) |
|---|---|---|---|---|---|---|
| idle (only the start house) | $1.2k | $100k | ~$75 | never | −$300 | −$1.1k |
| careful (3 listings, half in cash) | ~$40k | ~$61k | ~$1.0k | never | −$4k | −$14k (still ~$47k cash) |
| typical aggressive bot (6 listings, 77%) | ~$78k | ~$23k | ~$1.9k | hour 12 (24 min) | fine | **in debt by minute 24** |
| over-extended (8 listings, all-in) | ~$95k | ~$5k | ~$2.3k | **hour 3 (6 min)** | in debt | in debt at 6 min, **out at 16 min** unless they sell |
| burn-cycler (4 properties, 3 burns each, sitting burnt) | small worth | varies | ~$4.0k upkeep alone | when payouts run dry | | upkeep eats ~$56k |

So the careful player never goes negative, and the over-extended one does. The fix is always the same: **sell** (1.3× worth) to get back above $0, so debt is a liquidity crunch, not a death sentence. That's the 10-minute window the debt rule already gives. The rule of thumb for players: keep enough cash for the rest of the game's charges.
- Why 2% and not 3%: over a 30-min game, 2% × 14 = 28% of a property's worth, just under the 30% sell markup, so holding still beats nothing but loses to flipping. At 3% (42%), holding anything all game would be a guaranteed loss.
- Why a $50 flat base, not more: the starting house is worth ~$1k; at $200/h, upkeep alone would cost more than the house over a 30-min game.
- Why $150 per burn ×2 in Disrepair: a burn pays 1.6× worth (≈ $15.6k on a median listing). Upkeep should make a scorched portfolio a real liability (~$1k/h per thrice-burnt, unrepaired property) without cancelling the burn payout itself.
- The scenarios scale with the $50k / $250k balances (the charges are proportional to what you hold).

### 2.4 `in_debt_since` (set and clear)
Every balance change goes through the same SQL: `in_debt_since = CASE WHEN balance < 0 THEN COALESCE(in_debt_since, now) ELSE NULL END`. That covers actions (as today), auction settlement (winner and seller) and the hourly charge (each player). The existing game-over tick puts out anyone with `in_debt_since <= now − 10 min`, unchanged.
When a player goes from ≥ $0 to < $0 (any cause), news (`debt`): `<name> is in debt (<usd(balance)>): out of the game in 10 minutes unless they get back above $0.`

### 2.5 The hourly charge's writes (one transaction per game-hour, restart-safe)
- `game.penalty_hours_charged` (new, default 0) is the last hour charged. The tick charges hours `penalty_hours_charged + 1 …` that are due, one transaction each, and bumps the counter in that same transaction. A crash before commit charges nothing, and the retry charges it once.
- Per player, `ledger_entry` rows: reason `tax` (−sum) and reason `upkeep` (−sum), with `game_hour = h` (new column). Zero amounts aren't written. A partial unique index on `(game_id, player_id, reason, game_hour)` makes a double charge impossible even if the logic slips.
- News (`tax`), one line per hour for the whole game: `Hour <h>: the city collected <usd(total)> in property tax and upkeep.` (none if the total is $0), plus a `debt` line per player who just went negative.
- Event `penalty` (below).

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
The envelope and the audience semantics are in `tasks/contracts/realtime.md`. "Members" = the seller + the invitees (the `game_player` ids).

| type | payload | audience | when |
|---|---|---|---|
| `auction` | `{ action: "started", auction_id, bbl, seller_player_id, visibility, opening_price, ends_at }` | NULL (everyone) | start |
| `auction` | `{ action: "invited", auction_id, bbl, seller_player_id, visibility, ends_at, player_ids: [new invitees] }` | the seller + **all** invitees | invite (and invites sent with the start) |
| `bid` | `{ auction_id, bbl, player_id, amount, at }` | public: NULL · private: members | each bid |
| `auction` | `{ action: "passed", auction_id, bbl, player_id }` | public: NULL · private: members | each pass |
| `auction` | `{ action: "closed", auction_id, bbl, seller_player_id, status: "sold" \| "no_bids", winner_player_id, final_amount }` | NULL | settlement (timer, all passed, game end) |
| `auction` | `{ action: "cancelled", auction_id, bbl, seller_player_id, reason: "seller_out" }` | NULL | the seller went out (§1b) |
| `auction` | `{ action: "bids_voided", auction_id, bbl, player_id, high_bid: { player_id, amount, at } \| null }` | public: NULL · private: members | a bidder went out (§1b) |
| `property` | `{ market: { added: [bbl], removed: [] }, released_by: player_id }` | NULL | an out player's properties went back on the market (§1b) |
| `property` | `{ bbl, owner_player_id, on_auction }` | NULL | start (`on_auction: true`) and settlement |
| `player` | `{ player_ids: [seller, winner] }` | NULL | settlement (balances changed) |
| `penalty` | `{ hour, total, charges: [{ player_id, tax, upkeep, balance, in_debt_since }] }` | NULL (balances are already public in the snapshot) | each hourly charge |
| `news` | `{ id, kind, text }` (existing) | NULL | every news line above |

New news kinds: **`tax`**, **`debt`** (auction lines use the existing `auction` / `sale`). New event type: **`penalty`**. New ledger reasons: **`tax`**, **`upkeep`**.
Client handling: `bid` / `auction` update the auction window directly. `property`, `player` and `penalty` → a debounced snapshot refetch (the auction's `closed` too, to pick up ownership).

---

## 5. Snapshot additions (`GET /games/{id}`, MCP `get_game`)
```jsonc
{
  // … existing fields …
  "auctions": [Auction],              // every LIVE auction in the game, as the caller may see it (sealed ones included)
  "my_auction_invites": ["uuid"],     // live auctions you're invited to and haven't passed or bid on yet (details in `auctions`)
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
    "debt_limit_seconds": 600,
    "my_out_at": null                 // in_debt_since + 10 min while you're in debt
  }
}
```
Per-property figures: the client computes them with the formulas in §2.1 (`worth`, `burns` and `health` are already on `properties[]`).

---

## 6. MCP tools (same service functions as the routes; the parity test maps them)
| route | tool | arguments (+ optional `session_token` as today) |
|---|---|---|
| `POST /games/{id}/auctions` | `start_auction` | `game_id, bbl, visibility ("public"\|"private"), invite_player_ids?` |
| `POST /games/{id}/auctions/{aid}/invites` | `invite_to_auction` | `game_id, auction_id, player_ids` |
| `POST /games/{id}/auctions/{aid}/bids` | `bid` | `game_id, auction_id, amount` |
| `POST /games/{id}/auctions/{aid}/pass` | `pass_auction` | `game_id, auction_id` |
| `GET /games/{id}/auctions/{aid}` | `get_auction` | `game_id, auction_id` |

Results are the same JSON as REST. Errors carry the same message text. The MCP game guide gains a short section on auctions (60 s, invite-only private auctions, the bid cap, passing) and the hourly charges (keep cash for them; sell to get out of debt).

---

## 7. Migrations (numbers 20–22 of the economy's 20–24)
- **20 `economy`**: `game.penalty_hours_charged int NOT NULL DEFAULT 0`; `ledger_entry.game_hour int` + the partial unique index; ledger reason CHECK + `tax`, `upkeep`; `news_item.kind` CHECK + `tax`, `debt`; `game_event.type` CHECK + `penalty`; `auction_pass (auction_id, player_id, at, PK (auction_id, player_id))`; `auction.started_at timestamptz NOT NULL DEFAULT now()`; a partial unique index `auction (game_id, bbl) WHERE status = 'live'`.
- **21 `unique_character`**: in existing games, a later duplicate `(game_id, character)` gets `character = NULL` (it shows the account's username), so the index builds on a live DB. Then the partial unique index.

- **22 `out_players`**: `auction.status` CHECK + `cancelled`; `bid.voided_at timestamptz`; and `game_event.type` CHECK rebuilt with realtime's `presence` (20 had rewritten it without it).
- Also in 20: `auction.address text` (the street address, stored at the start).

**Coordination (shared CHECK lists):** `news_item_kind_check`, `game_event_type_check` and `ledger_entry_reason_check` are redefined with DROP + ADD. Any later migration that redefines them (Social 25–29) **must keep** `tax`, `debt` (news), `penalty` (events), `tax`, `upkeep` (ledger), plus realtime's `presence`. A test (`tests/db.rs`) inserts every value, so a dropped one fails loudly.

## 8. Notes for the user
1. **In a 10-minute game, debt can't put anyone out**: the debt limit (10 min) is as long as the game. There, debt only costs net worth (and the in-debt badge). It bites in 15/20/30-minute and dev games. If it should bite in 10-minute games too, a shorter limit (e.g. 4 min = 2 in-game hours) is a one-line change to `DEBT_LIMIT` in `game_over.rs`. Not changed without your call.
2. The **bidding cap** (§1) is my addition, to stop crewmates dumping unlimited money through a rigged auction.
3. **Private = invite-only, bids visible to members** (your brief), not sealed bids (the rules note).
4. Live auctions are **settled when the game ends**, before the standings.
5. Upkeep follows the building's **burn history**, so buying a torched building costs more to keep.
6. Existing tests that start 1-player games get a second player (the new start rule).
