
## The git index is shared between agents (2026-11-11)
- **What happened:** with workers editing the same checkout, I ran `git add <file> && git commit`. A plain `git commit` commits everything staged, so it took another worker's 22 staged `git mv`s into my "Tony picture" commit. `main` then had the moved files without their edits and didn't compile.
- **Rule:** in a shared checkout, always commit with explicit paths, `git commit -m "…" -- <paths>` (that's `--only`), and look at `git diff --cached --stat` first. Tell workers the same.

## Pushing from a shared checkout (2026-11-11)
- **Pushing without touching the shared tree:** when origin moved and the working tree holds other agents' unfinished files, don't `pull --rebase` (it needs a clean tree, and `--autostash` touches their files). Build the commit on origin/main with a temporary index: `GIT_INDEX_FILE=… git read-tree origin/main; git update-index --add --cacheinfo …; git commit-tree`. Push it, then `git update-ref` local main and `git reset <new> -- <paths that changed>`, so the index matches the new HEAD.
- **zsh gotcha:** `$C:refs/...` is parsed as the `:r` modifier, so write `${C}:refs/heads/main`. Unquoted `$P` holding newline-separated paths is one argument in zsh (no word splitting); use `xargs` or `${(f)P}`.
- **zsh gotcha:** never name a loop variable `path` (or `cdpath`/`fpath`): zsh ties lowercase `path` to `PATH`, so `while read path …` wipes PATH and every later command is "not found". Use `wt`/`dir`.
- **Commits made outside this tree:** a commit built with a temporary index (or in another worktree) lands on main but NOT in the shared working tree. Someone has to apply it to the tree, or the next commit of those files from here silently reverts it. Check `git diff HEAD -- <paths>` after moving HEAD.

## Shared checkout + migrations (2026-11-11)
- In a shared checkout, anyone's `cargo test` / server run compiles and migrates whatever files are on disk, including another worker's uncommitted migrations. That froze unfinished migrations in the shared test DB (and an edited one then broke it with VersionMismatch). **Rule:** every worker builds in its own worktree (AgentGrid create_worktree) with its own test database; verify main in a clean export (`git archive origin/main`) against a fresh DB.

## Two Rust toolchains on this machine (2026-11-11)
- **What happened:** a terminal started with `bash -lc` picked Homebrew's `/opt/homebrew/bin/cargo` (rustc 1.91), which ignores `rust-toolchain.toml`, and the build failed: sqlx 0.9 needs 1.94+.
- **Rule:** run backend builds with `~/.cargo/bin/cargo` (rustup, honours the pinned 1.96) or a shell whose PATH has `~/.cargo/bin` first. If you see "rustc 1.91.1 is not supported", it's the wrong cargo, not the code.

## Verify a worker's "all green" yourself (2026-11-11)
- The logging worker reported 104/104, but on a clean copy of main its redaction test failed 4 runs out of 5. Its capture used per-test `tracing::subscriber::set_default`, and tracing's global caches (per-site interest, max level) race when tests run in parallel. A test that only passes alone, or with `--test-threads=1`, is broken.
- **Rule:** to capture logs in tests, install ONE global subscriber (`Once`) that routes each line to a thread-local buffer, never per-test `set_default`. Before reporting a worker's work as done, run main's suite several times in a clean `git archive` copy.

## Backend tests across processes; live runs on a test DB (2026-11-11)
- **"Run the suite several times in parallel":** five `cargo test` processes at once on one test DB fail on clean main too (`social::news_pages_back_and_clear_is_per_player` assumes consecutive news ids; `live::wait_for_events_returns_within_100_ms_of_a_commit` is a 100 ms timing bound; `game_over:489`, `mcp:85`). Before blaming a change, run the same load on a clean `git archive origin/main` copy. The meaningful check is the suite run repeatedly (its tests already run in parallel threads): it must pass every time.
- **A live backend on a test DB** runs its background loops (market refresh, game over) for every leftover `in_progress` test game (hundreds). Expect their log lines and side effects (e.g. rows in the parcel store), or use a fresh DB for live runs.

## AgentGrid terminals (2026-11-11)
- `spawn_terminal` with `initialCommand` can fail silently ("shell not ready after 3s — the initial command was not typed"): the pane sits at a prompt. For servers, pass `command` + `args` (e.g. `/bin/zsh -c "…"`) instead, and read a pane's output before killing it (one I killed had in fact started).

## Porting a validator: ask what "invalid" means here (2026-11-11)
- **What happened:** porting the address categorizer into parcelAPI, I planned to reject PO boxes and every non-standard format, as its categories suggested. The user: a parcel is valid iff it has a street address (house number + street) **or a PO box**, plus coordinates; ZIP and format categories (unit, highway, hyphenated) never reject.
- **Rule:** a categorizer's categories are descriptions, not verdicts. When reusing one as a filter, list which categories drop data and confirm before building on it.
- **Also:** `Object.values({ "01": …, "10": … })` lists "10"/"11" first (integer-like keys sort before others). Iterate sorted keys when order matters.
- **Persistent volumes:** parcelAPI's DB survives deploys on Railway's volume, so schema changes need `SCHEMA_VERSION` (PRAGMA user_version) bumped in `preparedb.ts`; `rebuildReason()` then rebuilds on boot.

## Validity rule loosened: what a filter costs in data (2026-11-11)
- **What happened:** the "house number + street" rule (03ee20b) dropped ~27k real parcels named only by their street ("CARDER ROAD", "38 STREET", "PIER 9"), mostly vacant land, parking and open space. The user chose: valid = parcel data + an address with at least one letter + coordinates. Only blank, no-letter ("145") and no-coordinate parcels are dropped; intersections and relative locations are kept too.
- **Rule:** before shipping a filter, report how many rows each reason drops, with examples, so the user can judge the cost. A rule change counts as a schema change: bump `SCHEMA_VERSION` and add a line to `SCHEMA_CHANGES` (preparedb.ts), which is what the rebuild log and /health show.
- **Bun gotcha:** `describe.skipIf(cond)` still runs the describe body. Open files and DBs in `beforeAll`, never in the body, or a checkout without them errors.

## parcelAPI build: off the event loop, local disk, covering index (2026-11-11)
- **What happened:** on Railway the DB build sat in `fillMissingValues` for 9+ minutes with no output, and /health returned Railway's 502 instead of 503: bun:sqlite ran on the server's thread (blocking it), the DB was built on the network volume, and each neighbour search fetched ~50k table rows (with shape BLOBs) per parcel because the temp index only held Latitude.
- **Rules:** run long bun:sqlite work in a Worker (app.ts → buildWorker.ts) and post phases for /health. Build on `os.tmpdir()`, then copy to `<DB_PATH>.tmp`, fsync, check, rename. Log every slow pass with its row count and time. For range searches, check `EXPLAIN QUERY PLAN`: "USING INDEX" with a narrow key still reads the table row for every candidate, so make the index COVERING (fill: 124 s → 17 s; build: 125 s → 25 s locally).
- **SQLite:** `UPDATE … SET x = (subquery)`'s `.changes` counts rows set to NULL too. Dropping a big index leaves free pages (VACUUM: 321 → 258 MB). An APFS copy is a clone (0 s), so a local copy time says nothing about a network volume.

## Local parcel API from parcelAPI/data/ (2026-11-11)
- The parcel API always **downloads** its sources (`ZIP_LINK`, `CSV_RAW_LINK`) before a build, even when the files are already in `DATA_DIR`, and refuses to build if a link's HEAD check fails (the NYC Open Data CSV link times out often). To build from the main checkout's `parcelAPI/data/` without touching it: clone the files (`cp -c`) into your own dir, serve them with a tiny `Bun.serve` on a spare port, point `ZIP_LINK` / `CSV_RAW_LINK` at it, and give the API its own `DATA_DIR` (a different dir: the download renames into it) and `DB_PATH`. Build ≈ 35 s.
- Turning MCP on for a live run on your own DB: `INSERT INTO server_setting (key, value) VALUES ('mcp_enabled', 'true'::jsonb) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value` (no admin account needed).

## Dev shortcuts must keep the real game's rules (2026-11-11)
- **What happened:** the dev deal gave me "every third dealt property" (1–3), and the user saw two starting properties: the real rule is ONE starting property per player. **Rule:** a dev-only feature may change pace (the 10 s market loop) but not the game's rules; check `tasks/backend-plan.md` Decisions before inventing a dev rule.

## Headless map measurements (2026-11-11)
- `view.stationary` (ArcGIS 5.x) also waits for the render stage, which SwiftShader can keep busy for a long time: wait for `!view.animation` in scripts.
- Pointer-drift checks: Playwright moves the mouse to whole pixels, so anchor `view.toMap` at the same integer point (`x = Math.round(left + …)`, `sx = x - left`); a sub-pixel anchor reads as ~2.7 px of fake drift after 4 wheel steps in (it scales with zoom), 0.000 px once fixed.
- `innerText` of anything inside a closed `<details>` is "": open the section before reading a list (a reload re-collapses it).
- `page.waitForResponse` registered after the click can miss a fast response: create the promise before clicking.

## Test fixtures vs random game state; MCP calls emit presence (2026-11-11)
- **What happened:** a test inserted filler listings at `FIRST_BBL + 801…830`; the game's random start listings sometimes took one of those BBLs, so the test failed ~1 run in 5 with a duplicate key. **Rule:** hand-made rows go outside what the fake can deal (below `FIRST_BBL`), and run a new test several times before committing it.
- An agent's first MCP call in a game emits a `presence` (online) event. Tests that count events after a cursor must take the cursor after the agent's first call.
- **Live Railway games: hold pushes to main until the game ends.** Every push touching `backend/**` redeploys production: a restart mid-game (2026-11-12 04:03:24–27 UTC) dropped a `buy`, and a rule change (sell markup, 04:00:59) applied mid-game while agents still had the old guide from registration. Workers landing during a live prod game should commit and wait, or push only webapp/docs.

## MCP results are for agents, not the map (2026-11-12)
- Event payloads are stored once and shared by the WebSocket and `wait_for_events`. Trim agent-only noise (parcel outlines) in the MCP tool, never in `emit`: the map needs the outlines. `parcel_api::strip_outlines` does it; tests/live.rs checks both sides.
- `game_property.listed_at` is history (when it was listed; null = a starting property), not a status: it stays set after a buy, and joins use `listed_at IS NULL` to find starts. "On the market" = no owner and not foreclosed. Don't clear it on acquisition.
- Before reworking a tool's result because an agent "didn't get" a field, check what it already returns (start_auction already returned the whole auction); often the fix is the tool description.

## Time-gated rules and tests (2026-11-11)
- The insurance waiting period (economy.md §2e) means a property can't be burned for 2 game hours after its owner got it, starting properties included (held from the game's start). A test that burns right after `start_game` / a buy must act with a later `now` (`game::act(..., now)`; stay inside the 10-minute limit) or backdate `game_property.acquired_at`. Every new change of owner must set `acquired_at` (NULL when it leaves its owner).

## A data field that isn't a message still belongs in the chat (2026-11-13)
- **What happened:** accepted DM windows opened completely blank in prod. The pitch is stored on `dm_thread`, not in `chat_message`, so the history was `[]`; and the DM window passed no `empty` text to `ChatLog`, so nothing (not even a placeholder) rendered. Messages since did show; a pitch-only thread looked broken.
- **Rule:** a chat view composes everything the user saw in that conversation (request pitch, then messages), and every state (loading, failed, empty) renders a line. Check what the history endpoint actually returns before assuming the client lost data.
- **Local e2e without the :4000 parcel API:** clone `parcelAPI/db/locations.sqlite` (`cp -c`) and run the API with `DB_PATH=<copy> PORT=<free>`: ready in ~10 s, no download/rebuild. The host must `POST /games/:id/join` before `start` (creating a game doesn't join you; joining after the start is refused).

## Floating windows under the header (2026-11-13)
- **What happened:** in prod an auction window's title bar sat under the site header, so it couldn't be dragged back. `useDraggable` clamped only while dragging and only to the viewport (top = 0, the header's top, not its bottom), and never on open, resize or when the window grew. Bottom-docked windows grow upward: minimize, drag the bar to the top, restore → the window ends 400 px above the viewport.
- **Rule:** a positioning constraint must hold in every state, not just during the gesture that changes it: re-apply it on mount/show, viewport resize, the element's own resize and its container's resize (ResizeObserver), and clamp to the *usable* area (below fixed chrome), not the raw viewport. Verify with before/after headless runs that measure `elementFromPoint` on the handle, not just the rect.

## Parcel store indexed per game (2026-12-02)
- The SQLite parcel store used to be "one game at a time": any game's start emptied it, so games already running re-fetched their parcels from the parcel API. It now has `game_parcel (game_id, bbl)`; every `ParcelApi` method that serves a game takes its id, and lookups are scoped to it. **Rule:** never clear the store wholesale; a game's parcels go only at its teardown, and only those no other game indexes and no game in Postgres uses.
- The index is a superset of `game_property`: a listing a refresh took off stays indexed until teardown (its address still shows in "no longer on the market"). Startup syncs the index from `game_property` (backfill, drop games gone, purge orphans), so a deploy onto an old volume doesn't re-fetch live games.
- A BBL looked up for a game it isn't in is not served (warn `parcels asked for a game they aren't in`). Messages about such a BBL say `BBL <n>` instead of fetching its address from the parcel API.
- Live MCP runs without `/tmp/dev-agents/mcp.sh`: a stdlib Python JSON-RPC client (initialize → `mcp-session-id` header → `tools/call` with `session_token`) is ~30 lines. To act as players of an existing game after a restart, insert `session (token, account_id)` rows for them (tokens are plain text for now).

## Per-ownership flags follow acquired_at (2026-12-02)
- The burn rebalance added `game_property.insurance_claimed` (one insurance claim per ownership, economy.md §2f). Like `acquired_at`, it must be reset at **every** change of owner: `game::act` (one spot: `owner changed` after the rule runs), auction `settle` (only when the winner differs from the seller), the out-player release, and joins (column default). Grep `acquired_at` to find them all; a new owner-changing path must set both.
- Order of refusals matters for the message: a permanent refusal (claimed) goes before one whose text suggests a fix that wouldn't work ("already burnt: invest to repair it first").
- Integration tests that need several waiting periods in one 10-minute game: `UPDATE game SET seconds_per_game_hour = 30` after `start_game` (the wait becomes 60 s), instead of running `now` past `ends_at`.

## Abuse limits: testing buckets, events of deleted games (2026-12-02)
- **Token-bucket tests:** "send `burst` requests, the next is refused" is flaky: the bucket refills while the requests run (60 requests at 20/s refill ~1 token). Test at a fraction of the rates (`RATE_LIMIT_SCALE`-style scale) and count "until refused" within burst..burst+slack; unit-test exact numbers with an explicit `Instant`.
- **Events about a game you're deleting** can't be GAME_EVENT rows: the cascade deletes the row before the NOTIFY listener loads it. `events::announce` puts them straight on the hub (id from the events' sequence); the socket then closes 4404.
- Rate limits live in `AppState.guard`: tests that aren't about limits use `Guard::off()` (no limits, no challenge). A new `AppState { … }` in a test needs that field.
- **Gitignored files written inside a worktree die with it.** A worker that writes to ref/ (or any ignored path) in its own worktree loses it on `git worktree remove`: the NPC brief written to <worktree>/ref/agents/ vanished that way (2026-12-02). Durable notes go to the MAIN checkout's ref/ by absolute path.

## Background loops in tests; counting queries (2026-12-02)
- **A loop's tick acts on every game in the database**, and the test database holds every other test's games (and leftovers from earlier runs). A test that calls such a tick unscoped plays other tests' games at its own clock. **Rule:** a tick that tests call takes a scope (`bots::play::tick(…, only: Option<&[Uuid]>, …)`, like `presence::sweep(only_game)`); production passes None.
- **Counting SQL statements per call:** sqlx logs every statement at debug under target `sqlx::query`; with `tests::logging::Captured` (the one global test subscriber, thread-local buffers) count those lines between two points (`tests/bots.rs::a_tick_loads_each_bot_game_once`).
- **Rust:** a `const` has no fixed address (each use may be a new temporary), so `std::ptr::eq(style, &HARD)` is not a way to tell constants apart: give the struct a field (an enum) instead.
- **Headless Playwright here:** the global playwright package expects a newer chromium build than the cache has: pass `executablePath` to `~/Library/Caches/ms-playwright/chromium_headless_shell-1223/chrome-headless-shell-mac-arm64/chrome-headless-shell`. The registration challenge can be "plus", "minus" or "times": parse the operator.

## A new column on a FromRow struct fails at runtime, not at compile time (2026-12-02)
- **What happened:** adding `guest` to `Account` (and `account_columns!`) compiled and the new tests passed, but 4 bot tests failed with "no column found for name: guest": `bots/play.rs` selects the account's columns by hand (`a.id, a.kind, …`) for its `BotRow`. sqlx's `FromRow` only checks columns when a row is decoded.
- **Rule:** when a `FromRow` struct gets a field, grep for its other column lists (e.g. `rg "losses, (a\.)?created_at"` for `Account`), not just the `*_columns!` macro, and run the whole suite before calling it done.

## Guests are humans with a flag, not a fourth kind (2026-12-02)
- A guest ("Play now", `auth/guests.rs`) is `kind = 'human'` + `account.guest`: every game rule that counts humans (`end_if_over`, `humans_out`, pace, placements, the snapshot's `kind`, the webapp's badges) stays right with no change. Only what's specific to guests checks the flag: caps (`refuse_over_caps`), `login`, `is_admin`, MCP's `account()`, and the cleanup. A new rule about "people" should say whether guests are in or out, but default to treating them as humans.
- A composite endpoint built from existing service calls (`bots::quick_game`: create → join → add bots → start) isn't one transaction: undo the first step if a later one fails (`close_lobby`), or the leftover counts against the caller's caps. Tested with the fake parcel API's `down` switch (now also failing starting properties).

## A callback that changes the session must not reload with the old one (2026-12-02)
- **What happened:** the invite link's "Play as guest" made a guest (new session), joined, then called `load()`: the `useCallback` captured when the click handler was made, whose `token` was still null. It fetched the public card instead of the snapshot, so the guest (joined on the server) stayed on "Join this game". Unit tests of `joinAsGuest` passed; only the browser run caught it.
- **Rule:** after an await that changes state the callback depends on (session, ids), call the *latest* function (a ref updated each render: `latestLoad.current()`), not the closure's. Browser-check every flow that logs someone in mid-action.
- E2E runs that register several accounts hit the 5-signups-an-hour throttle: run the live backend with `RATE_LIMIT_SCALE=20` (also loosens the other limits).
## Tests that pass on macOS and fail on Linux CI (2026-12-02)
- **What happened:** the first GitHub Actions run failed 4 of 214 backend tests that always pass locally. (1) Linux's `Utc::now()` has nanoseconds, macOS's microseconds; Postgres keeps microseconds, so a `now` written and read back no longer compares equal. (2) macOS libc's `en_US.UTF-8` collation sorts by code point, glibc's doesn't ("Adriana" < "A.J." on Linux), so a test comparing `ORDER BY display_name` with Rust's `sort()` only held on macOS.
- The second run then failed `live::wait_for_events_returns_within_100_ms_of_a_commit` (354 ms on the runner). The 5 s safety re-check is what it guards against, so the bound is now 1 s (`live::wait_for_events_wakes_on_the_push`). Timing bounds in tests need CI-sized margins.
- **Rules:** a test comparing a time it passed in with one read back uses `tests::db_now()` (truncated to µs). CI's test Postgres is initialised with `--locale=C` to match the dev machines. Note that production Postgres (Linux) sorts names linguistically: don't assume byte order in app code.
- **Docker vs Railway:** Railway auto-detects a `Dockerfile` in a service's root and switches that service to a Docker build. Local Dockerfiles live in `docker/*.Dockerfile` (built from the repo root by `docker-compose.yml`), never in `backend/`, `webapp/` or `parcelAPI/`.
- **Checking prod for live games before a push:** MCP `list_games` only returns open lobbies plus the caller's own games, so a checker account can't see other people's in-progress games. Check the backend log since the last deploy instead: every `game started` game_id must also have `game ended` / `game torn down` / `lobby deleted` (railway logs --service backend).
