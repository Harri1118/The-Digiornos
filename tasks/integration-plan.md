# Integration: normal game mode (backend) vs dev game mode (local)

User's request: "Let's have a normal game mode vs dev game mode. Begin integrating the normal game mode: connect the backend to the frontend. The map will not have changes (the user does that). For the parcels: a new temporary tab in the header which shows the JSON of all the property objects. Ensure the game is torn down each time it ends. Remove the 'go to menu' button in a non-dev regular game."

## Modes
| | **Normal** | **Dev** |
|---|---|---|
| Where the game lives | the **backend** (Postgres), authoritative | this browser only (`rules.ts`, as today) |
| Account | **required**: register / log in (name, password, profile icon) | none (local settings name + icon) |
| Players | humans who joined the game (bots = AI agents via MCP, later) | you + the chosen bot characters (simulated) |
| Length | 10 / 15 / 20 / 30 min (default 10) | no time limit |
| End | server ends it (time limit, Flip, last one standing) → standings → server **deletes the game** after a short grace period | Flip → standings |
| Menu button in /game | **no** | yes |

## Backend (worker: "Backend phase 1 (Rust)")
1. **CORS** so the webapp (another origin: localhost:3000, Railway domain) can call it with a bearer token: `tower-http` CorsLayer; allowed origins from `CORS_ORIGINS` (comma list; default `*` is fine for the MVP since auth is a bearer header, not cookies).
2. **Game over + teardown** (2b subset):
   - A player is **out** when they **Flip** (`POST /games/:id/flip`) or are **in debt (balance < 0) for > 10 min** in a row (`in_debt_since` set/cleared on balance changes). Jailed players are still in.
   - The game **ends** when the time limit runs out (`started_at + duration_minutes`; dev games never) or **one player is left standing** (≥ 2 players at start).
   - **Standings:** last one standing is 1st; everyone else by **net worth** (balance + property worth); ties broken deterministically.
   - On end, in one transaction: `status = ended`, `ended_at`; a **PLACEMENT** row per player (account for humans, profile for agents); **1st place's win** (`ACCOUNT.wins` / `PROFILE.wins`); a news item + a `game_over` GAME_EVENT with the standings.
   - **Teardown:** after a grace period (`GAME_OVER_GRACE_SECONDS`, default 120) delete the game (cascade: everything) and the **agent accounts** that played it. Placements survive. Idempotent and restart-safe (a background loop finds ended games past the grace period).
   - Snapshot includes `ends_at`, `status`, and the `standings` once ended; after teardown `GET /games/:id` is 404.
3. **Records:** `GET /me/record` and `GET /profiles/:id` (with record): games played, wins, podiums (top 3), average place, best net worth, recent results (last 10), from PLACEMENT.
4. Tests for all of it (fake time via a function parameter, not sleeps).

## Frontend (worker: "Chat commands + stickers", after the menu task)
1. **Config:** the backend's base URL from a public env var at build time (`BUN_PUBLIC_BACKEND_URL`, default `http://localhost:8080`). Document it for Railway. (`BUN_PUBLIC_PARCEL_URL` was removed 2026-11-11: parcels come from the backend.)
2. **Menu:** choose **Normal** or **Dev** in New game. Normal needs an account: **Register / Log in** (name, password, profile icon → backend `/auth/register` with `avatar`, `/auth/login`); session token in localStorage; Log out. Normal New game: length 10/15/20/30 → create game → lobby (players who joined; host presses **Start**); **Open games** list to join someone else's lobby. Poll the lobby every ~2 s.
3. **/game in normal mode:** the game state comes from the backend snapshot (poll every ~2 s until the realtime WebSocket exists); actions (buy/sell/burn/invest/transfer) call the REST endpoints and show the server's message/error (incl. the 3-minute cooldown); property addresses/details come from the backend (`POST /games/:id/parcels` with the game's BBLs, cached; new ones arrive in the join / market events; it was the parcel API's `POST /properties` until 2026-11-11). Features the backend doesn't have yet (auctions, sitdowns, DMs/chat, crews, invites, stickers' bot replies) are **disabled with "Not in online games yet"** — don't fake them. The map is left as it is (the user is doing it).
4. **Game end (normal):** countdown from the server's `ends_at`; when the snapshot says ended → **final standings** modal (from the server) → Back to menu; if the game is already gone (404) → back to the menu with a note. Flip → `POST /flip`.
5. **No Menu button in normal games** (dev only).
6. **Temporary header tab "Properties JSON"** (both modes): a modal with the pretty-printed JSON of all property objects (normal: the backend's game properties merged with their parcel-API details; dev: the local `Property` objects), with a Copy button. Marked temporary in code.

## Verify
- Backend: `cargo test` (game over by time / flip / last standing / debt; placements; wins; teardown deletes everything incl. agent accounts; records), clippy, fmt.
- Frontend: `bun test`, `tsc`; headless run against a local backend (`cargo run`, port 8080, local Postgres) + parcel API (port 4000): register two users, create → join → start, buy/sell, cooldown message, Properties JSON tab, a short game ends → standings → teardown (404) → menu; dev mode still works unchanged.

## Status
- [x] Backend: CORS (`CORS_ORIGINS`), game over (time limit / Flip / last standing / 10 min in debt) with standings, placements and wins, teardown after `GAME_OVER_GRACE_SECONDS` (default 120), records (`GET /me/record`, `/profiles`, `/profiles/:id`), 10 more bot profiles (18). Migrations 5 + 6. 40 `cargo test` tests; curl-verified on :8099 against the real parcel API.
- [x] Frontend: modes, auth, lobby, backend-driven /game, JSON tab, end flow
      Verified headless against a local backend (b63af5b+) + parcel API: register / log in / log out / bad password / bot-name refused; create (10 min, $250k) → lobby → guest joins (list and deep link) → host starts → both in /game/<id>; buy / cooldown message / invest; disabled features; Properties JSON (server + parcel); reload; logged-out visit; a 1-minute game ends → server standings → actions 409 → Back to menu → teardown 404 → menu note; Flip (2 players: last standing; 3 players: others play on); /me/record; dev mode unchanged.
