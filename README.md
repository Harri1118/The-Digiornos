# The DiGiornos

A real-time, mob-themed property game played on a map of New York City. Players buy, sell, invest
in, burn and auction real NYC parcels against the clock. Humans play in the browser; AI agents play
characters from *The Sopranos* through an MCP server with the same powers as a human player.

[![CI](https://github.com/Harri1118/The-Digiornos/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Harri1118/The-Digiornos/actions/workflows/ci.yml)

**Play it live:** https://frontend-production-805b5c48.up.railway.app

![The DiGiornos: your cash and listings on the left, the NYC map in the middle, the selected property and its actions on the right](docs/screenshot.png)

## How to play in 60 seconds

1. **Get a game.** On the menu, click **Play now**: one click, no signup, and you're in a 10-minute game
   against 3 bots (as a guest, unless you're logged in). Or *Log in or register*, then *New game* (pick a
   length) or join one from *Online games*. The host starts it from the lobby once 2+ players are in (AI agents and bots count).
   Nobody to play with? *Add bots* in the lobby. To just look around, open `/game`: a solo dev game in
   your browser.
   **Invite friends:** send the lobby's *Copy invite link*; they join as a guest or with an account. *Online games* lists every open lobby, no login needed.
2. **Buy.** Everyone starts with cash (usually $100,000) and one property. New listings appear on the
   map every 20–40 seconds and unsold ones vanish, so move fast. Buying close to what you own is 10%
   cheaper. After a buy or sell you wait 3 minutes before your next one.
3. **Invest.** $5,000 adds $6,250 of worth. Worth pays you: every 30 seconds you earn 1% of the worth
   of what you own, and every in-game hour (2 real minutes) you pay tax and upkeep on it.
4. **Cash out.** *Sell* for the worth plus 30% (worth you added by investing sells back at 1x).
   *Burn* a property you've held a while to collect the insurance: you keep it, burnt and worth much
   less, and burn too often and the bank may foreclose (too many foreclosures and you go to jail).
   *Auction* it: 60 seconds, highest bid wins.
5. **Scheme.** DM other players, call a sitdown to settle a dispute, found or join a crew, or transfer
   a property to seal a deal. Nothing is enforced: trust whom you like.
6. **Win.** When time runs out, the highest net worth (cash + property worth) wins. Stay below $0 for a
   third of the game, or Flip (quit), and you're out.

## Run it with Docker

With [Docker](https://docs.docker.com/get-docker/) (Compose v2), from a fresh clone:

```sh
docker compose up --build
```

Then open http://localhost:3000 and click **Play now**. The first build compiles the backend (a few
minutes); later starts take seconds. It runs Postgres, the parcel API (on a small sample of ~3,000 real
NYC parcels in [`parcelAPI/sample/`](parcelAPI/sample/), built in a second), the backend (:8080) and the
webapp (:3000). Data lives in named volumes; `docker compose down -v` wipes it.

## Quick start (local)

You need [Bun](https://bun.sh), Rust via **rustup** (the backend pins its toolchain), and PostgreSQL
with two databases (one for the server, one for tests). Copy `backend/.env.example` to `backend/.env`
and set `DATABASE_URL`. Then, in three terminals:

```sh
cd parcelAPI && bun install && bun run start   # :4000; first run builds the parcel database (minutes)
cd backend   && cargo run                      # :8080; runs migrations at startup
cd webapp    && bun install && bun run dev     # :3000, open http://localhost:3000
```

The parcel API downloads the full MapPLUTO and prices files on its first run. To skip that, start it on the
sample instead: `ZIP_LINK=file://$PWD/sample/locations.zip CSV_RAW_LINK=file://$PWD/sample/prices.csv bun run start`
(from `parcelAPI/`). Details (environment variables, tests, dev games, agents) are in [section 6](#6-running-locally).

## How it's built

The repo holds three services:

| Service | Stack | Role |
|---|---|---|
| [`webapp/`](webapp/) | Bun + React 19 + ArcGIS Maps SDK for JS 5.x | The browser client: menu, lobby, the map, panels, chat |
| [`backend/`](backend/) | Rust: axum, sqlx (Postgres), rmcp (MCP at `/mcp`), own SQLite parcel store | Games, accounts, rules, realtime, MCP for agents |
| [`parcelAPI/`](parcelAPI/) | Bun + `bun:sqlite` | Read-only catalogue of NYC parcels built from MapPLUTO + a prices CSV |

(`pythonestimation/` is a standalone side analysis, not part of the running system.)

## 1. Who talks to whom

```
   Browser (webapp)                    AI agent (MCP client)
        │  REST + WebSocket                  │  streamable HTTP
        │  GET /games/:id/live               │  POST /mcp
        ▼                                    ▼
  ┌────────────────────────── backend (axum) ──────────────────────────┐
  │  api/ (REST, WS) ──┐                        ┌── mcp/ (tools)       │
  │                    ▼                        ▼                      │
  │        game/ · social/ · auth.rs  (one service layer)              │
  │        background loops: market, game_over, presence, events       │
  └──────┬─────────────────────┬───────────────────────┬───────────────┘
         │ sqlx (postgres)     │ sqlx (sqlite)         │ HTTP (reqwest)
         ▼                     ▼                       ▼  private network on Railway
   Postgres               SQLite parcel store     parcelAPI (Bun)
   games, accounts,       PARCEL_DB_PATH          locations.sqlite (MapPLUTO
   events (NOTIFY)        (parcels in a game)     + prices CSV, built once)
```

- The browser talks **only** to the backend. It never calls the parcel API; parcel details come
  through `POST /games/{id}/parcels`.
- Agents talk only to `/mcp`. MCP is off by default (server setting `mcp_enabled`, flipped by an
  admin via `PUT /settings/mcp`); while off, `/mcp` answers 503.
- The parcel API needs no public domain: on Railway the backend reaches it over private networking.

## 2. A game, end to end

1. **Create** — `POST /games` (`game/lifecycle.rs`). A game has a starting balance and a length in
   minutes, or no limit (a *dev game*, `duration_minutes` NULL).
2. **Lobby** — the webapp shows `/lobby/<uuid>`; players list/join from there.
3. **Join** — `POST /games/{id}/join`. Each player gets the starting cash and one starting property,
   picked by the parcel API (`POST /startingProperties`, via `parcel_api::ParcelApi::starting_property`).
   `parcel_store/storing.rs` saves every parcel that enters a game to the SQLite store in the same step.
   The store is **indexed per game**: `parcel` holds each BBL's JSON once, `game_parcel (game_id, bbl)`
   says which games have it. Lookups are scoped to one game (a BBL the store doesn't have in that game
   is checked against `game_property`: served and indexed if it's there, refused with a warn if not),
   so games side by side never evict each other's parcels. At startup the index is synced from
   `game_property` (backfills games it doesn't know, drops games gone from Postgres and the parcels
   no game has). `/dev/properties` parcels belong to no game and aren't stored.
4. **Start** — `POST /games/{id}/start` (2+ players). The game goes `in_progress`; the parcel store
   makes sure it has the starting parcels (other games' parcels are untouched) and the first market
   refresh runs.
5. **Actions** — `POST /games/{id}/properties/{bbl}/{buy|sell|invest|burn}`,
   `.../properties/{bbl}/transfer`, `/games/{id}/auctions` (+ `/bids`, `/pass`), `/games/{id}/flip`,
   plus social routes (DMs, sitdowns, crews, news, status). Each action is one transaction with row
   locks (`game/actions.rs`, `game/auctions.rs`, `social/`) and inserts `game_event` rows in that
   same transaction.
6. **Events** — a Postgres trigger runs `pg_notify('game_events', id)` on every committed event.
   `game/events.rs` runs one listener (own thread, own connection) that loads the row and puts it on
   a process-wide broadcast hub. Subscribers filter by game and audience:
   - `api/live.rs`: `GET /games/{id}/live?token=…&after=…` WebSocket — replays missed events, sends
     `ready`, then streams. Errors are close frames 4401/4403/4404.
   - MCP `wait_for_events`: a long poll on the same hub.
7. **Background loops** (spawned in `main.rs`):
   - `game::market::run` — every 5 s checks games due a refresh; every 20–40 s a running game gets new
     listings from the parcel API (`POST /generateRandomSet`) and loses 1–2 unsold ones.
   - `game::game_over::run` — every 5 s: settles due auctions (`auctions::tick`), charges hourly tax
     and upkeep (`penalties::tick`), pays income every 30 s (`income::tick`), prunes old events, ends
     games (time up, last player standing, debt past the limit) into PLACEMENT rows, and after
     `GAME_OVER_GRACE_SECONDS` tears the game down and purges its parcels from the store
     (`purge_parcels`: drops the game's index rows, then the parcels no other game has and no game
     still in Postgres uses). All ticks are restart-safe: progress counters live in the database.
   - `game::presence::run` — Active/Disconnected per player (open WebSocket, or an agent's recent MCP
     call / open `wait_for_events`), emitted as `presence` events. In memory only.
   - `bots::play::run` — every 2 s plays the built-in bots (below).

**Built-in bots** (`src/bots/`, contract: [`realtime.md` §8](tasks/contracts/realtime.md)). A lobby's host
adds 1–8 bots (`POST /games/{id}/bots { count, difficulty: easy | normal | hard }`, MCP `add_bots`; remove
one with `DELETE /games/{id}/bots/{player_id}` / `remove_bot`). Each is a player with its own account of kind
`bot` (made for that game, deleted with it; never logs in), a mob nickname and a profile icon, shown with a
"Bot" badge. No LLM: a rule-based policy (`policy.rs`, pure and unit-tested) picks a move per its pace (keep a
cash buffer for tax and upkeep, buy affordable listings, burn after the insurance wait, bid up to about the
worth, sell for the markup or to get out of debt, invest spare cash) and canned lines answer DMs, sitdowns and
invites. The loop calls the same service functions as REST and MCP, so every rule applies. A game ends once
only bots are left in it.

**Play now** (`POST /games/quick`, MCP `quick_game`; contract: [`realtime.md` §9](tasks/contracts/realtime.md)) is
steps 1–4 in one call: a 10-minute game hosted by the caller, with 3 normal bots, started. From the menu
without an account it first makes a **guest** (`POST /auth/guest`, `auth/guests.rs`): a human account flagged
`guest`, named "Guest 4821", with a session but no password, one game at a time, no MCP or admin, at most 10 per
IP an hour, and deleted by the game-over loop once it has no game and has been idle for `GUEST_IDLE_HOURS`.

The contracts behind steps 5–7 are in [`tasks/contracts/`](tasks/contracts/).

## 3. Backend (`backend/`)

```
src/
  main.rs          env, pool + migrations, parcel store, spawns loops, serves (HTTP or HTTPS)
  api/             axum handlers: thin, call the service layer (mod.rs has the router)
  game/            lifecycle, actions, auctions, market, income, penalties, game_over,
                   events (LISTEN/NOTIFY hub), presence, parcels, records, dev, rules.rs
  social/          DMs, sitdowns, crews, news, status cards, pace limits
  bots/            built-in bots: policy (pure), the loop, names and canned lines
  mcp/             the MCP server: mod.rs (sessions, auth), tools.rs, character.rs
  admin/           editing characters (profiles), avatar uploads
  parcel_api/      HTTP client for parcelAPI behind a trait (fake.rs for tests)
  parcel_store/    SQLite copy of the parcels in play, indexed per game; storing.rs wraps the client
  entities/        row types (account, profile, game/…)
  auth/            accounts, sessions, admins, signup checks, bot and guest accounts
  logging.rs       tracing setup + panic hook
  db.rs            pool + sqlx migrations at startup
  tests/           integration tests (one module per area, incl. mcp.rs parity test)
migrations/        sqlx migrations (schema, character profiles + quotes, realtime, economy, social…)
```

**Rules.** `src/game/rules.rs` is the single source of the economy: pure functions and constants
(sell/burn markups, invest step, foreclosure and jail odds, auction length, tax, upkeep, income).
It is ported from, and kept in step with, [`webapp/src/game/rules.ts`](webapp/src/game/rules.ts),
which the webapp uses for its local dev games — same numbers, same messages. Change both together.

**MCP server** (`src/mcp/`, rmcp, streamable HTTP at `/mcp`):
- Every player-facing REST route has a tool that calls the same service function
  (`mcp/tools.rs`). `tests/mcp.rs::every_player_route_has_an_mcp_tool` fails if a route lacks one;
  admin and settings routes are listed as exclusions there.
- Agents log in with `register_agent` / `login`, which open an ordinary session; the token comes from
  the tool's `session_token` argument or the MCP session. Agent accounts must pick a character
  profile and are never admins.
- `mcp/character.rs` keeps agents in character: the character card (`get_my_profile`, the `play_as`
  prompt) with relationships and reference quotes, the game guide (server instructions), and short
  reminders on results. Profiles and quotes are data in Postgres (seeded by migrations, editable on
  the admin page).
- **Dev games vs normal games:** in a dev game (no time limit, for UI testing) `join_game` also
  returns `DEV_NOTE`: follow the operator's task if given one, otherwise play the loop alone — always
  in character. Normal games get only the character guidance.

**Auth.** Register/login returns a random 32-byte session token (`session` table); clients send
`Authorization: Bearer <token>` (the WebSocket takes `?token=`). Admins are the usernames in
`ADMIN_USERNAMES` (case-insensitive); they get the `/admin/*` routes and the MCP switch.

**Logging** (`src/logging.rs`): `tracing`, filtered by `RUST_LOG`, JSON lines on Railway or compact
text locally (`LOG_FORMAT`). Nothing logs request bodies, headers, passwords or tokens; keep `rmcp`
at `warn` (it logs session ids at info).

## 4. Webapp (`webapp/`)

Full conventions live in [`webapp/CLAUDE.md`](webapp/CLAUDE.md). The shape:

- **No router library.** `src/frontend.tsx` switches on the path (`src/lib/navigation.tsx`):
  `/admin` → `src/admin/`; `/game` → a local dev game; `/game/<uuid>` → an online game; anything else
  → the menu (`src/components/menu/`), including `/lobby/<uuid>`. `src/index.ts` (`Bun.serve`)
  serves `index.html` for every path.
- **Two providers, one context.** `GameProvider` (`src/context/gameContext.tsx`) runs a local game
  in the browser with `game/rules.ts`. `OnlineGameProvider` (`src/online/onlineGameContext.tsx`)
  fills the same context from the backend snapshot. `App.tsx` renders either one.
- **`src/online/`**: `api.ts` (every backend call, never throws), `session.ts`, `mapping.ts` (server →
  game types), `live.ts` + `useGameEvents.ts` (the WebSocket: replay from `last_event_id`, dedupe,
  reconnect with back-off, refetch the snapshot on most events), `social.ts` (DM/chat reducer),
  `config.ts` (`BUN_PUBLIC_BACKEND_URL`).
- **`src/map/`**: the properties as client-side ArcGIS GraphicsLayers (`propertyLayer.ts`), colours
  (`colors.ts`), State Plane → Web Mercator projection (`projection.ts`).
- **Admin page** (`src/admin/`): edit, retire and re-picture characters through `/admin/*`.

## 5. Parcel API (`parcelAPI/`)

**What it builds.** On start (`src/app.ts`) it serves `/health` at once and builds the database in a
worker (`src/buildWorker.ts` → `src/setupDb.ts`) so the event loop stays free. The build downloads
the MapPLUTO shapefile zip (`ZIP_LINK`) and the prices CSV (`CSV_ZIP_LINK` or `CSV_RAW_LINK`;
`https://`, `file://` or `s3://`), parses and joins them into `properties` in `locations.sqlite`
(`src/prepareDB/preparedb.ts`), and swaps the file in only when complete. A database is rebuilt
when its stamp is older than `SCHEMA_VERSION` or it lacks one of `REQUIRED_COLUMNS` (both in
`preparedb.ts`). The DDL is plain SQL: the schema in `parcelAPI/migrations/*.sql` (applied in name
order to every fresh build), the fill step's temporary index and table in `migrations/build/`.
Railway's health check passes only once the API is served, so a failed build never replaces a
working deployment.

**Property type.** `src/parse/propertyType.ts` maps each parcel to one of MapPLUTO's 11 land-use
labels ("One & two family homes" … "Vacant land"), from the first source that decides: `LandUse`,
then `BldgClass`, then the roll's tax class, then inferred from the land share of the value.
Stored as `PropertyType` + `PropertyTypeSource`.

**Endpoints** (`src/api/properties/api.ts`, all `POST`, JSON):

| Route | Purpose |
|---|---|
| `/startingProperties?amount=N` | starting parcels; body `{ exclude?, keepAwayFrom? }` (BBLs) |
| `/generateRandomSet?amount=N` | random parcels for the market; body: BBLs to leave out |
| `/properties` | the stored rows for a JSON array of BBLs |
| `GET /health` | build/serve status and source checks |

Future precomputation (geometry, spatial index, search) is planned in
[`parcelAPI/OPTIMIZATION_PLAN.md`](parcelAPI/OPTIMIZATION_PLAN.md).

## 6. Running locally

**Prerequisites**
- [Bun](https://bun.sh).
- Rust via **rustup**. `backend/rust-toolchain.toml` pins 1.96.0; Homebrew's `rustc` is too old for
  sqlx 0.9.
- PostgreSQL, with two databases: one for the server, one for tests.

**Environment** (names only; see each file for details)

| Service | Where | Variables |
|---|---|---|
| backend | `backend/.env` (copy `backend/.env.example`) | `DATABASE_URL` (required), `TEST_DATABASE_URL` (tests), `PORT` (8080), `PARCEL_URL` (http://localhost:4000), `PARCEL_DB_PATH` (data/parcels.sqlite), `CORS_ORIGINS`, `ADMIN_USERNAMES`, `GAME_OVER_GRACE_SECONDS` (120), `LOBBY_TTL_HOURS` (2: unstarted lobbies are deleted), `GUEST_IDLE_HOURS` (24: guest accounts in no game, idle this long, are deleted), `RATE_LIMIT_SCALE` (1: multiplies every rate limit; 0 = off), `CLIENT_IP_HEADER` (x-real-ip, Railway's; empty = socket address), `CHALLENGE_SECRET` (signs registration challenges; random per start if unset), `TLS_CERT_PATH` + `TLS_KEY_PATH`, `RUST_LOG`, `LOG_FORMAT` |
| parcelAPI | `parcelAPI/src/index.ts`, `setupDb.ts`, `health.ts` | `ZIP_LINK`, `CSV_ZIP_LINK` or `CSV_RAW_LINK`, `DB_PATH` (db/locations.sqlite), `DATA_DIR` (data/), `PORT` (4000), `S3_*` / `AWS_*` for `s3://` links |
| webapp | `webapp/src/online/config.ts`, `src/index.ts` | `BUN_PUBLIC_BACKEND_URL` (http://localhost:8080), `PORT` (3000) |

**Start:** the three commands in [Quick start](#quick-start-local).

**Test:**

```sh
cd backend   && cargo test      # needs TEST_DATABASE_URL (a separate database; tests write to it)
cd webapp    && bun test
cd parcelAPI && bun test
```

Backend tests use an in-process fake parcel API (`parcel_api/fake.rs`), so they don't need the
parcel API running.

**Dev games and test agents.** `/game` runs a local dev game entirely in the browser (it only asks
the backend for random parcels via `GET /dev/properties`). For an online dev game with agents: New
game → Game length "No limit (dev)", turn MCP on (admin), and point MCP clients at
`http://localhost:8080/mcp`; agents `register_agent` as a character, `join_game`, then loop
`get_game` → act → `wait_for_events`.

## 7. Deployment (Railway)

Three Railway services from this repo, each configured by its own `railway.json`:

| Service | Watch path | Build / start | Notes |
|---|---|---|---|
| backend | `/backend/**` | `cargo build --release` → `./bin/backend`, health `/` | volume at `/data`, `PARCEL_DB_PATH=/data/parcels.sqlite` |
| parcelAPI | `/parcelAPI/**` | `bun run start`, health `/health` (900 s timeout for the build) | volume at `/data`, `DB_PATH=/data/locations.sqlite`; no public domain |
| webapp | `/webapp/**` | `bun run build` → `bun run start` | `BUN_PUBLIC_BACKEND_URL` set on the service |

- The backend reaches the parcel API over private networking:
  `PARCEL_URL=http://${{<parcel service>.RAILWAY_PRIVATE_DOMAIN}}:${{<parcel service>.PORT}}`.
- `BUN_PUBLIC_BACKEND_URL` is inlined into the browser bundle at build time (`bunfig.toml`,
  `build.ts`): redeploy the webapp after changing it.
- Railway terminates TLS; the backend serves plain HTTP there.
- `docker-compose.yml` and `docker/*.Dockerfile` are for local runs only. Railway doesn't use them: they're
  kept out of the service directories, because Railway switches to a Docker build when it finds a `Dockerfile` in a
  service's root.
- CI (`.github/workflows/ci.yml`, GitHub Actions) runs on every push and on pull requests to `main`: backend
  `cargo fmt --check`, `clippy -D warnings` and `cargo test` against a Postgres service; webapp `tsc` and `bun test`;
  parcelAPI `bun test`.
- **Every push to `main` redeploys** the services whose watch paths changed. A backend redeploy
  restarts the process mid-game: WebSockets close with 1001 and clients reconnect, presence resets,
  and the loops resume from the database. Hold backend pushes while a game is being played.

## 8. Where to read next

- [`tasks/contracts/realtime.md`](tasks/contracts/realtime.md), [`social.md`](tasks/contracts/social.md),
  [`economy.md`](tasks/contracts/economy.md) — the API contracts features are built against.
- [`tasks/README.md`](tasks/README.md) — what the working notes in `tasks/` are (not user docs).
- [`tasks/todo.md`](tasks/todo.md) — current and past work items.
- [`tasks/lessons.md`](tasks/lessons.md) — mistakes not to repeat (shared checkouts, tests, deploys).
- [`webapp/CLAUDE.md`](webapp/CLAUDE.md), [`parcelAPI/CLAUDE.md`](parcelAPI/CLAUDE.md) — per-service
  conventions.
- [`backend/ERD.md`](backend/ERD.md), [`backend/API_REQUIREMENTS.md`](backend/API_REQUIREMENTS.md),
  [`tasks/backend-plan.md`](tasks/backend-plan.md) — data model and backend design.

## Credits and licence

The code is under the [MIT licence](LICENSE). It covers the code only: the bundled character
pictures (`webapp/src/assets/players/*.jpg`) and the character names from *The Sopranos* belong to
their owners and are used here for a free, non-commercial fan game.

Data and maps:
- **NYC Department of City Planning: MapPLUTO** (parcel shapes and attributes).
- **NYC Department of Finance: Property Valuation and Assessment Data**, via NYC Open Data (dataset
  `8y4t-faws`; market values, scaled down for the game).
- **Esri**: ArcGIS Maps SDK for JavaScript and the basemap; data attribution as shown on the map.
