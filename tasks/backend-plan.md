# Backend plan (Rust: axum + Postgres + MCP)

Spec: `backend/ERD.md` (tables, decisions, realtime). Game rules: `webapp/src/game/rules.ts` (+ `rules.test.ts`): the backend must apply the same rules (it becomes the authority). Game/UX rules: `.agent-grid/notes/the-digiornos-rules-ux-flow.md`.

## Decisions (from the user)

- **Accounts:** username + password, plain text, checked at login (MVP: no hashing/OAuth/encryption; fix later). Login returns a `SESSION` token used by the web app and by MCP.
- **Agents** play the non-human players through the **MCP server** (`/mcp`, streamable HTTP, same server). They register via MCP (`ACCOUNT.kind = agent`) and **must pick a `PROFILE`** (a character). Humans don't need one. Agents get **context to speak and act like their character** (persona, voice, playstyle) when they join, from `get_my_profile`, and as an MCP prompt per profile.
- **Every REST action is also an MCP tool** (one service layer, two front doors), so agents can do whatever players can. **Rule:** a new player route (auctions, sitdowns, DMs, crews…) lands together with its MCP tool calling the same service function; `tests_mcp::every_player_route_has_an_mcp_tool` reads the router and fails otherwise.
- **Game creation:** humans, from a menu/lobby UI that comes later. For now games are created through the API (and tests).
- **Joining:** each joining player gets **one starting property**: the parcel API's `POST /startingProperties` picks the **cheapest real house** near a random spot **far from the other players' starts** (pass their BBLs as `keepAwayFrom`). Worth = parcel price / `GAME.price_scale` (e.g. 100). Later: regions (north Jersey / Newark for some NPC profiles, NY for others), not now.
- **Game over:** the game ends when the **time limit** runs out (`GAME.duration_minutes`, **default 10 minutes** for now; the menu offers 10/15/20/30) **or** only **one player is left standing** (others Flipped; jailed players are still in). A player is **out** when they Flip or stay **in debt (balance < $0) for more than 10 minutes** in a row (`in_debt_since`). Standings: the last one standing is 1st (auto win), the rest ranked by **net worth** (cash + property value). Write a **`PLACEMENT`** row per player (account for humans, profile for agents; survives the cleanup) — profiles/accounts expose a record from them (games, wins, podiums, average place, best net worth, recent results). Send the standings as a `game_over` event, wait a short grace period (a few minutes) so clients can show them, then award a **win**: to the human's `ACCOUNT.wins`, or, for an agent, to its **`PROFILE.wins`**. Then **delete all the game's data** (cascade from `GAME`) and **delete the agent accounts** that played it.
- **Realtime:** each change writes a short-lived `GAME_EVENT` row (deleted after ~1 hour) and `NOTIFY game_events, '<id>'`. One Rust task holds `LISTEN` (`sqlx::PgListener`) and broadcasts in-process; **browsers** get their events over `/games/:id/live` (WebSocket, filtered by audience); **agents** read the same feed with the MCP tool `wait_for_events(after_id, timeout)` (long poll), plus resource-updated notifications where the client supports them.
- **Chat:** sitdown messages kept in full, deleted when the sitdown ends; DM messages stay (closing a window deletes nothing); a DM starts as a request (`DM_THREAD`).
- **Crews:** clans; everyone starts in none; capo invites; inviting another crew's capo merges their crew into the inviter's; capo leaving dissolves.
- **Prices:** scaled down (`GAME.price_scale`); not meant to be accurate.
- **Market refresh loop (server task per running game):** every **10–15 min** add **5–15** properties from the parcel API's `POST /generateRandomSet` with **every BBL already in the game as the exclude list**; at each refresh remove **4–5 unsold listings** (delete their `GAME_PROPERTY` rows: not permanent, they can be dealt again).
- **Game clock:** RTS, an in-game hour every **2 real minutes** (`GAME.seconds_per_game_hour = 120`).
- **Trade cooldown (per player):** after a buy or sell, **only that player** waits **3 real minutes** before their next buy or sell (`GAME_PLAYER.trade_cooldown_until`); other players are unaffected. Refused with the time left.
- **Humans** register with a name, password and **profile icon** (`ACCOUNT.avatar`); the menu/register UI comes later. "Antonio Alto" in the webapp is a placeholder. Only bots have a `PROFILE`.
- **HTTPS:** the backend serves HTTPS when given a certificate (`TLS_CERT_PATH` + `TLS_KEY_PATH`, rustls), plain HTTP otherwise (e.g. behind Railway's TLS).

## Phases

| # | What | Verify |
|---|---|---|
| 1 | Postgres schema as `sqlx` migrations (`backend/migrations/`), `PROFILE` seed (the 8 characters: persona / voice / playstyle), register + login + sessions (REST), optional HTTPS | `cargo test` against a local test DB; `curl` register → login → authorized call; HTTPS with a self-signed cert |
| 2 | Games: create, join (starting property via the parcel API), snapshot; port `rules.ts` to Rust; ledger; trade cooldown; game clock; **market refresh loop**; game over (wins, cleanup, agent deletion) | Rust tests mirroring `webapp/src/game/rules.test.ts`; a scripted game end-to-end |
| 3 | `GAME_EVENT` + trigger + listener task + WebSocket + retention cleanup | two WebSocket clients see each other's actions; private bids stay private |
| 4 | MCP server at `/mcp`: tools = REST actions + `wait_for_events`; per-profile prompts; resources | an AgentGrid worker registers as a profile and plays + chats in character through MCP |
| 5 | Webapp talks to the backend instead of local rules | today's browser checks, against the backend |

## Where code goes (`backend/src`)

Full layout and the reasoning: `tasks/backend-layout.md`.

```
main.rs db.rs error.rs auth.rs   boot; pool + migrations; ApiError; accounts + sessions (shared by REST and MCP)
api/        REST handlers only: mod.rs (AppState, router, CORS), accounts.rs, games.rs, profiles.rs, auctions.rs
mcp/        MCP front door: mod.rs (server), tools.rs (one tool per REST route), character.rs (character card)
game/       service layer shared by REST and MCP: mod.rs (shared helpers), lifecycle.rs, actions.rs,
            rules.rs (+ economy constants), market.rs, game_over.rs, records.rs, events.rs,
            auctions.rs (auctions + out players' release), penalties.rs (hourly tax + upkeep, `pay`)
parcel_api/ parcel API client (trait + HttpParcelApi + Parcel), fake.rs (tests)
entities/   DB row types + column macros
tests/      #[cfg(test)] DB/HTTP tests: mod.rs (shared helpers), auth, api, db, profiles, games, game_over, mcp
```

- New REST routes: a handler in `api/`, logic in the service layer. Each route also needs an MCP tool in `mcp/tools.rs` (the `tests/mcp.rs` parity test checks).
- Live updates (phase 3): the LISTEN task and broadcast go in `game/events.rs`; the `/games/{id}/live` WebSocket handler goes in `api/live.rs`.
- Social (2b): a top-level `social/` module (`dms.rs`, `sitdowns.rs`, `crews.rs`, `news.rs`), a service layer next to `game/`.
- Tests: pure unit tests stay inline (`#[cfg(test)] mod tests`); DB/HTTP tests go in `tests/<topic>.rs`, and shared helpers in `tests/mod.rs`.

## Status
- [x] Phase 1: sqlx migrations for every ERD table (incl. the RTS/market/cooldown/avatar columns; no GAME_EVENT trigger yet), 8-profile seed, register/login/logout/me with Bearer sessions, optional HTTPS (rustls). 8 `cargo test` integration tests on `digiornos_test`; curl-verified over HTTP and HTTPS (self-signed).
- [x] Phase 2a: parcel API client (trait + in-process fake for tests); games: create / list / join (starting property far from the others) / start / snapshot (in-game clock); rules.ts ported to `src/game/rules.rs` (same numbers and messages; no close-by discount yet) behind buy / sell / burn / invest / transfer, each one transaction with row locks + ledger + news + events; per-player 3-min trade cooldown; market refresh loop (every 10–15 min: −4–5 unsold, +5–15 new). Migrations 3 (placement, `in_debt_since`) and 4 (`game_player.character` nullable for humans, `market` news kind). 32 `cargo test` tests; curl-verified against the real parcel API.
- [ ] Phase 2b: auctions, sitdowns, chat/DMs, crews, game over (debt rule, standings, placements, wins, cleanup, agent deletion), records/stats endpoints
  - [x] 2b social (contract `tasks/contracts/social.md`): `src/social/` service layer + `api/social.rs` + 22 MCP tools (same service functions; parity test green). DMs with first-contact **requests** (pitch ≤ 140; accept/decline; a declined player may ask again after 10 s), paginated history kept for the game; **sitdowns** (≥ 2 others, jail blocks; accept/decline/leave with "X has joined/left the sit-down." lines; only the caller Salutes; ends by itself when nobody's left or the caller goes out (DB trigger on `out_reason`); messages deleted on end); **crews** (name ≤ 24, Capo-only invite/kick, merge keeps the inviter Capo, leave/dissolve); **news** (snapshot latest 15, `GET /news?before=&limit=`, per-player Clear); server-built **status cards** (private, or shared as a `card` message); stickers = the webapp's 24 emoji. **Agent pace:** 5 s between messages per agent account (DB-locked; 429 says how long). Every change writes `game_event` rows with the right audience (a DM never reaches a third player). Snapshot gains `crews`, `my_invites` (crews, sitdowns, dms), `my_sitdowns`, `news`, `news_cleared_through`. Migration 25. 18 tests (14 DB/HTTP + 4 unit); curl + MCP verified live on a scratch DB.
  - [x] 2b economy (contract `tasks/contracts/economy.md`): **auctions** (`game/auctions.rs`, `api/auctions.rs`, MCP `start_auction` / `invite_to_auction` / `bid` / `pass_auction` / `get_auction`): public, or private = invite-only with bids and passes visible to members only (event audience); 60 s; bids must beat the high bid, capped at cash + property worth − leading bids elsewhere; pass; closes on time (game-over tick), when everyone but the high bidder has passed, or at game end (settled before the standings); the winner pays even into debt. **Penalties** (`game/penalties.rs`): 2% property tax + upkeep ($50 + $150 per burn, ×2 while burnt) every in-game hour, strictly before the time limit (4 charges in a 10-min game, 14 in 30); one transaction per hour with `game.penalty_hours_charged` + a unique ledger index (restart-safe, exactly once); `tax`/`debt` news, `penalty` event; `in_debt_since` set/cleared in one place (`penalties::pay`). **Start rules:** ≥ 2 players (agents count), one character per game (unique index + 409). **Out players** (Flip or debt): properties back on the market as listings with their upgrades, their auctions cancelled, their bids void (high bid falls back). Snapshot gains `auctions`, `my_auction_invites`, `penalties`. Constants in `game/rules.rs`. Migrations 20–22. 15 tests (13 DB/HTTP + 2 unit; 88 on main with social); curl + MCP verified live against local Postgres and the real parcel API. **Open with the user:** the rates, the bid cap, out players' net worth = cash only, debt can't knock anyone out of a 10-min game.
- [x] Phase 3: realtime (LISTEN/NOTIFY → hub → WebSocket `/games/:id/live` + `wait_for_events`), presence, MCP switch. Details: `tasks/realtime-social-plan.md` status, contract `tasks/contracts/realtime.md`.
- [x] Phase 4: MCP server at `/mcp` (rmcp 3.9, streamable HTTP, same axum server): 19 tools (`register_agent`, `login`, `logout`, `get_my_profile`, `get_my_record`, `list_profiles`, `get_profile`, `list_games`, `create_game`, `get_game`, `join_game`, `start_game`, `flip`, `buy`, `sell`, `burn`, `invest`, `transfer`, `wait_for_events`), each calling the REST route's service function; the `play_as` prompt and server instructions (character card + game guide); a "You are …" reminder on `get_game` / `wait_for_events`; `wait_for_events` polls `game_event` every 500 ms (phase 3 swaps in LISTEN/NOTIFY behind `events::wait`). Account per call: `session_token` argument, else the MCP session's login, else `Authorization: Bearer`. Parity test over the router source. 4 MCP tests (46 in all); curl-verified against the real parcel API.
- [ ] Phase 5
- [x] Parcel API: `POST /startingProperties?amount=N&minMiles=3&radiusMiles=1` (body `{ exclude?, keepAwayFrom? }`: cheapest class-1 house near a random spot far from the other starts; relaxes the distance rather than fail) + `POST /properties` (body `[BBLs]`). 20 tests; on the real DB: 1.4 s startup, ~13 ms per call, 9 starts ≥ 3.1 miles apart across all 5 boroughs.


## Database future (user, 2026-11-11)
One Postgres database for now. Later, game logic may be moved into separate fresh databases, with migrations squashed and reloaded. Keep game-scoped tables (everything under `game`, cascading from it) separable from the account-level ones (account, session, profile, profile_relationship, placement, server settings): no new foreign keys from account-level tables into game tables.
