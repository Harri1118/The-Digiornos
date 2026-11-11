# Backend `src/` layout: proposal

Status: **done** (see "Result" at the end).

This is a pure refactor. It changes only moves, module paths, `use` lines, visibility, and comments that name files. Behaviour, API, SQL and migrations stay the same. Every move uses `git mv`.

## Today (what's "everywhere")

```
src/
  main.rs db.rs error.rs auth.rs
  games.rs (630: lifecycle + actions + shared helpers)  rules.rs  market.rs  game_over.rs  records.rs
  events.rs  character.rs  mcp.rs (674)                  ← MCP worker, uncommitted
  tests.rs  tests_games.rs  tests_game_over.rs  tests_mcp.rs
  mod.rs                       ← never declared, never compiled ("pub mod api; pub use api::*"); kept, see below
  api/ mod.rs  api.rs (3 lines: root_handler → clippy module_inception)  games.rs  profiles.rs
       player/ mod.rs (Credentials)  id.rs (9)  login.rs (23)  register.rs (31)
  entities/ mod.rs account.rs profile.rs  game/{mod,player,property}.rs  parcel/{mod.rs (1 line), property.rs}
  parcelAPI/ mod.rs  fake.rs  collect_addressrs.rs (empty, not declared anywhere)
```

Baseline: `cargo clippy --all-targets` gives exactly 1 warning (`module_inception`, `src/api/mod.rs:1`). Static count: **46 tests**: rules 19, character 1, tests 9, tests_games 6, tests_game_over 7, tests_mcp 4. The other worker's new test makes 47. I'll record the real `cargo test` number right before the move.

## Target tree

```
src/
  main.rs            boot: env, pool, spawn the loops, serve, graceful shutdown (unchanged)
  db.rs              connect + embedded migrations
  error.rs           ApiError / ApiResult
  auth.rs            accounts + sessions + CurrentAccount extractor (service shared by REST and MCP)

  api/               REST front door (axum handlers only)
    mod.rs           AppState, router(), cors(), root_handler   ← api/api.rs folded in (fixes module_inception)
    accounts.rs      /auth/register, /auth/login, /auth/logout, /me + Credentials  ← api/player/{mod,id,login,register}.rs
    games.rs         /games/…
    profiles.rs      /profiles, /me/record

  mcp/               MCP front door (/mcp)
    mod.rs           service(), shutdown(), DigiornosMcp, account resolution, prompts, ServerHandler   ← mcp.rs
    tools.rs         tool argument structs + the #[tool_router] impl (+ #[cfg(test)] tool_names)  ← split out of mcp.rs
    character.rs     character card, GAME_GUIDE, STAY_IN_CHARACTER                      ← character.rs

  game/              game service layer, shared by REST and MCP
    mod.rs           shared helpers: find_game, lock_game, member_id, load_player, ledger, post_news, emit,
                     parcel_api_down, …, plus `pub use` of the lifecycle/actions items   ← games.rs "shared helpers"
    lifecycle.rs     NewGame, create / list / join / start / snapshot                   ← games.rs (top half)
    actions.rs       Action, ActionResult, act, write_outcome, TRADE_COOLDOWN           ← games.rs "actions"
    rules.rs         ← rules.rs (its inline unit tests stay inline)
    market.rs        ← market.rs
    game_over.rs     ← game_over.rs
    records.rs       ← records.rs
    events.rs        ← events.rs

  parcel_api/        parcel API client (was parcelAPI/)
    mod.rs           ParcelApi trait, HttpParcelApi, Parcel                             ← + entities/parcel/property.rs
    fake.rs          #[cfg(test)] FakeParcels
    collect_addresses.rs   renamed from collect_addressrs.rs (user decision); empty, still undeclared

  entities/          DB row types (FromRow) + column macros
    mod.rs  account.rs  profile.rs
    game/ mod.rs  player.rs  property.rs

  tests/             #[cfg(test)] mod tests; DB/HTTP tests against TEST_DATABASE_URL
    mod.rs           shared helpers (see below)
    auth.rs  api.rs  db.rs  profiles.rs  games.rs  game_over.rs  mcp.rs
  mod.rs             untouched, uncompiled: kept for helpers, per the user
```

That's 4 folders of real size plus `entities/`. Nothing is more than one level deep except the existing `entities/game/`.

## What moves where (git mv first, then edits)

| From | To | Notes |
|---|---|---|
| `games.rs` | `game/mod.rs` → split into `lifecycle.rs`, `actions.rs` | `git mv` keeps history on mod.rs. The `// ---- actions ----` and `// ---- shared helpers ----` sections already mark where to cut. Helpers stay in `mod.rs`, so the children can still use the private `load_property` / `address_of` with no visibility change. `mod.rs` re-exports `NewGame, Action, ActionResult, GameSummary, Joined, Snapshot, create_game, …`, so callers only change `crate::games` → `crate::game`. |
| `rules.rs market.rs game_over.rs records.rs events.rs` | `game/` | `crate::games::{emit, find_game…}` → `crate::game::{…}`; `crate::rules` → `crate::game::rules`, etc. |
| `mcp.rs` | `mcp/mod.rs` (+ `mcp/tools.rs`) | If the rmcp macros (`#[tool_router]` / `#[tool_handler]` across two files) cause trouble, I'll keep it as one `mcp/mod.rs` and say so. I won't work around the macros. |
| `character.rs` | `mcp/character.rs` | Only MCP uses it today. |
| `api/api.rs` | folded into `api/mod.rs` (deleted) | Fixes `module_inception`; drops `pub use api::*`. |
| `api/player/register.rs` + `mod.rs`, `id.rs`, `login.rs` | `api/accounts.rs` | 4 files (~75 lines) → 1. Router paths `player::login::login` → `accounts::login`. I'm not calling it `api/auth.rs`, because it would sit next to `crate::auth`. |
| `parcelAPI/` | `parcel_api/` | Drops `#[allow(non_snake_case)]` on the `mod`. |
| `entities/parcel/property.rs` | into `parcel_api/mod.rs` (`parcel_api::Parcel`) | It's the parcel API's DTO, not a table. Every other `entities/` type is a DB row. `entities/parcel/` goes away. |
| `tests*.rs` | `tests/*.rs` | See below. |
| `src/mod.rs` | **stays where it is, untouched** | Kept for helpers, per the user. Still not declared, so still not compiled. |

Comments that name files get updated: the `mcp.rs` header, `api/mod.rs` ("src/mcp.rs"), `games.rs` ("game_over.rs"), and the parity test's message. `include_str!("api/mod.rs")` in the MCP parity test becomes `include_str!("../api/mod.rs")`. That last one matters: the test greps the router source.

## Tests

**Recommendation: `src/tests/` as an in-crate `#[cfg(test)] mod tests`, not a lib.rs + `backend/tests/` split.** Here's why:
- The tests reach crate internals on purpose: `pub(crate)` `member_id` / `load_player`, `game_over::check_game(now)`, `market::refresh_game`, `mcp::tool_names` (`#[cfg(test)]`), and the `#[cfg(test)]` `parcel_api::fake`. Integration tests in `tests/` build the lib *without* `cfg(test)`. So `FakeParcels` would need a cargo feature or would ship in release, and a dozen internals would turn `pub`. That's a visibility change that buys nothing for a single binary.
- Every `tests/*.rs` file is its own crate: one link per file, shared helpers through `tests/common/mod.rs`, and a slower `cargo test`.
- One `mod tests` in `main.rs` keeps today's semantics exactly.

Pure unit tests stay inline (`rules.rs` 19, `character.rs` 1). That's idiomatic for pure functions.

Split (by topic). Each source file is `git mv`'d to where most of its tests go, then the rest are cut over:

| File | Tests (count) | From |
|---|---|---|
| `tests/mod.rs` | helpers only: `test_pool, test_app, unique_username, call` + `human, lobby, listings, player_id, clear_cooldowns, assert_ledger_matches` | `tests.rs` + `tests_games.rs` helpers (today `tests_mcp`/`tests_game_over` import from `tests_games`) |
| `tests/auth.rs` | register_login_me_logout, wrong_password_is_401, duplicate_username_is_409, bad_input_is_400_json, missing_or_invalid_token_is_401, agents_need_a_real_profile (6) | `tests.rs` (git mv) |
| `tests/db.rs` | deleting_a_game_cascades, placements_survive_the_game_and_the_account (2) + the other worker's new migration test if it's a schema test | `tests.rs` |
| `tests/profiles.rs` | profile_seed_has_the_28_characters, records_add_up (2) | `tests.rs`, `tests_game_over.rs` |
| `tests/api.rs` | cors_preflight_allows_the_webapp (+ `with_origin` helper) (1) | `tests_game_over.rs` |
| `tests/games.rs` | 6 | `tests_games.rs` (git mv) |
| `tests/game_over.rs` | 5 | `tests_game_over.rs` (git mv) |
| `tests/mcp.rs` | 4 | `tests_mcp.rs` (git mv) |

Decided: split by topic (not a 1:1 rename). The character-voices worker's new test in `tests.rs` goes to the file that matches its topic (`db.rs` if it's a migration/seed check, `profiles.rs` if it's about profiles).

## Room for what's coming (no code now)
- **Phase 3 realtime:** the LISTEN task and broadcast live in `game/events.rs`. The `/games/{id}/live` WebSocket handler goes in `api/live.rs`.
- **2b social** (`tasks/realtime-social-plan.md` names `social/dms.rs, sitdowns.rs, crews.rs, news.rs`): top-level `src/social/`, a service layer next to `game/`. The worker can follow its plan unchanged.

## Also fixed along the way
- clippy `module_inception` (`api/api.rs`).
- `parcelAPI` → `parcel_api`, and its `#[allow(non_snake_case)]` goes.
- `entities/parcel/` (a 1-line `mod.rs` around one DTO) goes away.
- Test helpers now live in one module instead of `tests_mcp` → `tests_games` → `tests` imports.

## Left alone (mentioned only)
- `migrations/postgres/` and `migrations/sqlite/`: empty subfolders. sqlx's `migrate!()` ignores them.
- `backend/db/`: empty.
- `backend/.agent-grid/`: AgentGrid attachments/terminals, not code.
- `src/mod.rs`: kept for helpers, per the user (untouched, not declared).

## Docs to update
- `tasks/backend-plan.md`: the only src path in docs is `src/rules.rs` → `src/game/rules.rs`. Also add a short "Where code goes" section with this tree, plus the homes for what's coming: `game/events.rs` (LISTEN + broadcast), `api/live.rs` (WebSocket), and `src/social/` (social services).
- `backend/ERD.md`: has no `src/` paths today, so no change.
- No `CLAUDE.md` mentions backend paths (`parcelAPI/` and `webapp/` have their own; there's no `backend/CLAUDE.md`).

## Decisions (from the lead, 2026-11-11)
1. `collect_addressrs.rs`: first "keep the name", then the user decided to rename it to `collect_addresses.rs`; it moved into `parcel_api/` (still undeclared).
2. `src/mod.rs`: do not delete. It stays where it is, untouched and uncompiled, kept for helpers, per the user.
3. Tests: split by topic.
4. Docs: add the "Where code goes" section to `tasks/backend-plan.md` (live updates: `game/events.rs` + `api/live.rs`; social: top-level `src/social/`).

## Step 2 checklist (after "go")
1. `git pull --rebase`; check that the other two workers' commits are in. Record `cargo test` (count) and clippy.
2. `git mv` everything, then fix `mod` / `use` / paths → `cargo build`.
3. Split `games.rs`, `mcp.rs`, `api/player`, and the tests → `cargo test`: same count. `cargo clippy --all-targets`: 0 warnings. `cargo fmt`.
4. Run the server on a spare port with local Postgres. `curl localhost:<port>/` → "System up".
5. Update docs, `git add` only backend files that were moved or edited plus this file, make one commit, then `pull --rebase` → `merge-base --is-ancestor origin/main HEAD` → push.

## Result (2026-11-11)
- Before: 47 tests (`cargo test`), clippy 1 warning (`module_inception`). After: the same 47 tests (identical names; only their module paths changed), clippy `--all-targets` 0 warnings, `cargo fmt` clean, server on :18087 answers `/` → "System up" and `/profiles` with JSON.
- Final test layout: game::rules::tests 19, mcp::character::tests 1, tests::{auth 6, api 1, db 2, profiles 3 (incl. the new `every_profile_has_character_details`), games 6, game_over 5, mcp 4}.
- `tests/mod.rs` now also holds `token` and `wins` (were private in tests_game_over.rs), because `records_add_up` (now in profiles.rs) uses them too.
- `mcp/tools.rs` uses `#[tool_router(vis = "pub(super)")]` so `mod.rs` can build the router; `tool_names` is re-exported from `mcp` for the parity test.
- History note: the `git mv`s were swept into f530c1b and 1bef8b3 by a shared-index commit; the follow-up commit carries the edits and new files.
