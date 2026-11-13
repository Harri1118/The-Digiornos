# Plan: split the Client DB from the Game DB (2026-11-13)

**Status:** plan only, awaiting the user's approval. Nothing changed in code, Railway or prod.

**Goal (the user's words):** account data goes to the **Client DB**; game state stays in the **Game DB**; `DATABASE_URL` is renamed **`GAME_DATABASE_URL`** (hard cut, no fallback). The backend stays **one binary** (splitting it into a client manager + game server is out of scope), but the code gets a clean seam so that split is easy later.

**Follow-up (future, not approved):** game sessions on separate game servers: [game-session-servers-plan.md](game-session-servers-plan.md). This split's `client` module seam is its prerequisite.

## What exists today (read-only checks)

- **Railway** (project "The Digournos", production): `Backend`, `Frontend`, `Parcel API`, **`Game DB`** (the current Postgres, private host `postgres.railway.internal`, 0.9 GB) and **`Client Data`** (new Postgres 18, private host `postgres-74e0c98d.railway.internal`, volume empty). Both DB services expose `DATABASE_URL` (+ `PG*`). The backend's `DATABASE_URL` points at **Game DB**. Nothing references Client Data yet.
- **One Postgres, 23 tables, 32 migrations** (`backend/migrations/`), one pool (`db::connect`, `sqlx::migrate!()` at start-up). Tests use `TEST_DATABASE_URL`. No CI workflows in the repo (checks run locally).
- **LISTEN/NOTIFY** (`game::events::start_listener`) listens on the same DB (game events).

## a. Table split

| Client DB (who you are) | Game DB (what happens in a game) |
|---|---|
| `account` (humans + agent accounts) | `game`, `game_player`, `game_property` |
| `session` | `auction`, `auction_invite`, `auction_pass`, `bid` |
| `profile` (characters: persona, voice, quotes, wins) | `dm_thread`, `chat_message` |
| `profile_relationship`, `profile_avatar` | `sitdown`, `sitdown_member`, `crew`, `crew_invite` |
| `placement` (each finished game's result, the records) | `news_item`, `game_event`, `ledger_entry` |
| `server_setting` (MCP on/off) | |

Ambiguous ones, with my recommendation:
- **Profiles (characters)** → **Client DB.** They're identity/catalogue data: agent accounts point at them, admins edit them, and their wins are records. The game needs only a character's name and picture, which it copies at join (below).
- **`placement` and the `wins` counters** → **Client DB.** They're the player's history and outlive the game (the game's rows are deleted 2 min after it ends).
- **`server_setting`** → **Client DB.** It's server/admin configuration, not game state.
- **`account.last_message_at`** (the agents' 5 s message pace, locked inside game transactions) → move to **`game_player.last_message_at`** in the Game DB. Pace becomes per player per game; agents play one game at a time, so behaviour doesn't change.

## b. Cross-DB references and how each works after the split

No foreign keys or transactions across the two databases; references become plain ids, checked by the app.

| Today | After |
|---|---|
| `game.host_account_id → account` (FK) | id only. The host is authenticated (Client DB) before the game is created. |
| `game_player.account_id → account` (FK) | id only, set at join from the authenticated account. |
| `game_player.character → profile` (FK) | id only. At join the backend reads the profile (Client DB), refuses retired ones as today, and **copies `name`, `avatar`, `kind` (human/agent)** onto new `game_player` columns. |
| Every player query joins `account` + `profile` for name/avatar/kind (`entities/game/player.rs` `player_columns!/player_from!`, `social/crews.rs`, `social/sitdowns.rs`, `game/penalties.rs`, `game/game_over.rs` ×5, `game/lifecycle.rs`) | Read the copied columns from `game_player`; no join. Trade-off: renaming a character or uploading a picture mid-game shows from the next game on (fine). |
| Game end writes `placement`, `account.wins`, `profile.wins` in the same transaction as the game's end (`game_over::end_game`) | The game ends in the Game DB (one transaction, as now), then the results are written to the Client DB **after commit**. Recorded idempotently: `placement` gets a `game_id` column with a unique key `(game_id, account_id/profile_id)`; the wins counters move to "count of 1st places in `placement`" (no counter to double-increment). The Game DB marks `game.results_recorded_at`; the game-over loop retries any ended game without it, and **teardown waits for it**, so a Client DB hiccup delays the record and never loses it. |
| Teardown deletes the game (cascade) **and** the agent accounts it created (`game_over::teardown_if_due`) | **Open item (the user will revisit): keep the current behaviour.** After the Game DB delete commits, the same agent accounts are deleted in the Client DB (and their sessions cascade). If that second step fails it's logged and retried next tick; a leftover agent account is harmless. |
| Sessions / login (`auth.rs`, MCP `session_token`) | Client DB only. Game handlers receive an `Account` and use its id. Same number of queries per request as today. |
| Agent pace (`social/pace.rs` locking `account`) | `game_player.last_message_at` (above), inside the same Game DB transaction as now. |
| Records API (`game/records.rs`), `get_my_record`, the stats pane | Client DB (`placement`). |
| Admin (profiles, avatars, MCP switch) | Client DB. |
| MCP character content (`mcp/character.rs`: voice, quotes, relationships, reminder) | Client DB (read-only); the reminder's "is this a dev game / am I out" part reads the Game DB by ids. |
| LISTEN/NOTIFY | Unchanged: events are game data, the listener connects to `GAME_DATABASE_URL`. |

Partial failure, generally: every multi-DB operation is ordered so the Game DB commit happens first and the Client DB step is idempotent and retried (results, agent cleanup). Nothing ever needs both to commit atomically.

## c. Code shape

- **Two pools** in `AppState`: `client: PgPool`, `game: PgPool`. `db::connect_client` / `db::connect_game`, each running its own migrations at start-up.
- **Env vars (hard cut):** `GAME_DATABASE_URL` and `CLIENT_DATABASE_URL`, both required; the binary refuses to start if either is missing and **does not read `DATABASE_URL`** at all (start-up error names the new variables). Tests: `TEST_GAME_DATABASE_URL` and `TEST_CLIENT_DATABASE_URL` (two separate test DBs, so any leftover cross-DB join fails a test instead of passing by accident).
- **Two migration sets:**
  - `backend/migrations/game/`: the existing 32 files move here unchanged (prod's `_sqlx_migrations` history keeps matching), plus new ones: add `game_player.name/avatar/kind/last_message_at`, backfill them, add `game.results_recorded_at`; and, **in a later release**, drop the client tables and the cross FKs from the Game DB.
  - `backend/migrations/client/`: a fresh baseline: the client tables' current schema (with `placement.game_id` + its unique key) and the character seed data consolidated from the 15 seed migrations.
- **The seam for the later server split:** a `client` module (`client::accounts`, `client::sessions`, `client::profiles`, `client::records`, `client::settings`) that owns every query on client tables and takes the client pool. Game code calls only those functions (e.g. `client::records::record_results`), never SQL on client tables. Later, that module becomes an HTTP client to the client-manager service without touching game code. A grep test (`no client table names in game SQL`) keeps it honest.
- **Local / docs:** `backend/.env.example`, `README.md` (env table, running tests), `backend` docs and `tasks/contracts/*` updated; local setup gets `digiornos_client` + `digiornos_game` (+ the two test DBs). Your current local DB becomes the local Game DB, and the same copy script (below) fills the local Client DB.

## d. Prod migration (needs your approval; exact Railway changes)

Do it with **no live game** (a running game would survive, since its data stays in Game DB, but results recording and logins blip during the restart).

1. **Back up** Game DB: `pg_dump` over `railway connect` (or a Railway backup), kept locally under `ref/`.
2. **Prepare Client Data (no downtime yet):** run the client migrations once against it (the binary gets a `migrate-client` mode; run locally with Client Data's URL via `railway run`). It now has the empty client schema.
3. **Maintenance window (≈5 min), with no live game:** stop the backend (scale to 0); `pg_dump --data-only` of the six client tables from Game DB → load into Client Data (`placement.game_id` stays NULL for old rows); verify row counts + a checksum per table.
4. **Switch (one go, the hard cut).** Railway variables on **Backend**:
   - add `GAME_DATABASE_URL = ${{Game DB.DATABASE_URL}}`
   - add `CLIENT_DATABASE_URL = ${{Client Data.DATABASE_URL}}`
   - delete `DATABASE_URL`
   then push the new code (it reads only the new names) and start the backend. The Game DB migrations add the new `game_player` / `game` columns; the client tables in Game DB are left untouched (unused) for now.
   Verify: existing users log in with their existing sessions (sessions were copied), admin + MCP switch work, profiles and records show, an agent registers and joins, a game ends and its placements land in Client DB.
5. **Later (after a few days):** a Game DB migration drops the six old client tables and the cross FKs.

Why not deploy the code first with both URLs on Game DB: two migration sets in one database share sqlx's `_sqlx_migrations` table and would each see the other's versions as unknown. One cutover avoids that.

**Rollback (until step 5):** revert the commit and restore `DATABASE_URL = ${{Game DB.DATABASE_URL}}` on Backend: the old code runs on Game DB, whose client tables are intact as of the copy. Accounts, sessions and results created after the cutover would need copying back (the copy script in reverse). The step-1 `pg_dump` is the last resort.

## e. Steps, checks, effort, risks

| # | Step | Check |
|---|---|---|
| 1 | `client` module + two pools + env hard cut, migrations split into two folders (no data change) | `cargo test` green on two separate test DBs; a grep test finds no client tables in game SQL |
| 2 | Denormalise player display onto `game_player`, move pace there, results outbox (`placement.game_id`, `results_recorded_at`, retry loop, teardown waits) | New tests: join copies name/avatar/kind; results recorded once even if the client write fails first; teardown waits; agent cleanup after teardown |
| 3 | Copy script (`backend/scripts/copy_client_data.sh`: dump six tables, load, count + checksum) | Run locally: local DB → local client DB, counts equal, the app works on both |
| 4 | Docs + `.env.example` + README | — |
| 5 | Prod steps d.1–d.4 (your approval, exact variables above; one ≈5-min maintenance window) | Smoke tests listed per step |
| 6 | Drop old tables from Game DB (separate approval, days later) | Tests + a prod game |

**Effort:** about 2 days of work (steps 1–4 ≈ 1.5 days, prod migration ≈ an hour with verification, cleanup later).

**Risks:**
- A missed cross-DB query → caught by running all tests on two separate DBs plus the grep test.
- Lost results if the Client DB is down at game end → outbox + retry; teardown waits.
- Mid-game character renames no longer show (copied at join) → acceptable, documented.
- Hard cut: a deploy without both new variables fails to start, and old code without `DATABASE_URL` fails too → variables and code change in the same window (step d.4), with the backend stopped; Railway keeps the previous deployment if the new one fails its health check.
- Two connection pools double the connections (2×10) → well within Railway Postgres limits.
- Agent accounts are deleted in a second step after teardown → open item, unchanged behaviour, a failure only leaves a harmless account.
