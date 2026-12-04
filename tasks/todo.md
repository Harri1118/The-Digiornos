# Pre-announcement backlog (user, 2026-12-03)

To do before the public announcement. Not started; each needs a plan first.

- [ ] **Google OAuth sign-in.** Add "Sign in with Google" alongside username/password, guests and agents. Set up a Google Cloud org/project and an OAuth client (consent screen, authorised redirect URIs for the Railway frontend/backend and localhost); the backend verifies Google ID tokens and links them to an account. Keep it inside `backend/src/auth/` so it moves with the Client DB split (`tasks/db-split-plan.md`).
- [ ] **Email verification for Google sign-ins.** Only accept Google accounts whose email is verified (`email_verified` in the ID token); decide whether to restrict to certain domains or the org. Store the verified email on the account (Client data).
- [ ] **Admin statistics dashboard.** On the admin page: players (humans, guests, agents, bots), sign-ups over time, active and recent games, game outcomes, rate-limit/abuse hits, MCP on/off, and health of each service, so it's clear everything is set before and after the announcement.
- [ ] **Move assets to the storage bucket.** Serve avatars, profile pictures and other images from the Railway storage bucket instead of storing them in the database (today `profile.avatar` is seeded by migrations). The DB keeps only a key/URL. Includes migrating existing assets and a fallback while they move.

# Public launch backlog (2026-12-02)

Goal: the public repo and the live site are ready for strangers to try. Items are numbered as the user picked them (2 credentials and 3 naming: no change). Each item: its own worker, worktree and branch; tests green; a browser check with screenshots for UI items. Before every push to main: confirm prod has no in_progress game (hold and report if one is live). Deploys are batched per wave. The DB split (tasks/db-split-plan.md) stays unmerged; account code added here lives behind one module so it ports.

## Waves (order + dependencies)

| Wave | Items (parallel within a wave) | Depends on | Deploy |
|---|---|---|---|
| 1 | **A** docs: #1 MIT LICENSE (code only; third-party assets noted), #13 tidy (tasks/README.md, dig-sol-system one-liner, data/map credits), #11 README restructure (screenshot, live demo, 60 s how-to, quick start, then architecture; no Solana) · **B** #5 rules rebalance · **C** #4 abuse protection | — | one batch (backend + webapp) |
| 2 | **D** #6 built-in server bots ("Add bots" in the lobby) | B (rules), C (rate limits exempt in-process bots) | batch |
| 3 | **E** #7 guest "Play now" vs bots | C (signup throttle / challenge), D (bots) | batch |
| 4 | **F** #8 new-player guide + tooltips · **G** #9 invite links + public lobby list · **H** #10 "Connect your own AI agent" page | E (lobby/menu settle first); F/G/H touch different files | one batch |
| 5 | **I** #12 docker compose (Postgres + backend + parcel API + webapp, small sample parcel set) + GitHub Actions CI (cargo test/clippy/fmt, bun test/tsc) + README badge; final README pass (Play now, bots, agent page) | all | CI only / docs |

## Items

- [x] #1 LICENSE: MIT for the code. The bundled character pictures (webapp/src/assets/players) and character names are third-party: MIT doesn't cover them; say so in the README credits.
- [x] #13 tasks/README.md ("working notes, not docs"), dig-sol-system/README one line ("future integration, not part of the game yet"), credits: NYC Open Data (DCP MapPLUTO; DOF Property Valuation and Assessment via Open Data), Esri basemap, NJOGIS only if NJ ships.
- [x] #11 README: screenshot/GIF first, live demo link, "how to play in 60 s", local quick start, then the existing architecture. No dig-sol-system / Solana.
- [x] #5 Rules rebalance (decided below): tests, game guide, MCP tool descriptions, NPC brief, webapp mirror + button reasons.
- [x] #4 Abuse protection: per-account + per-IP rate limits (REST + MCP); signup throttle + server-issued challenge on registration; cap on open lobbies/games per account; auto-cleanup of lobbies not started within N hours (prod has 2 stale admin lobbies: deleting them on deploy needs the user's OK); host "Cancel lobby" (REST + MCP tool + button).
- [x] #6 Built-in bots: "Add bots" (count, difficulty) in the lobby; rule-based play through the same rules/cooldowns/debt limits; canned chat for DMs/requests; distinct names/avatars, bot badge; one server loop, light on the DB.
  - Branch `launch/bots` (2026-12-02): account kind `bot` + `game_bot` (migration 41), `POST/DELETE /games/{id}/bots` + MCP `add_bots`/`remove_bot`, `backend/src/bots/` (pure policy, 2 s loop, canned lines), lobby control + Bot badge. Contract: realtime.md §8. Screenshots: /tmp/launch-bots/.
- [x] #7 Guest "Play now": one click, temporary guest account, a game vs bots, cleanup of guests; account code in one module (ports to the Client DB later).
  - Branch `launch/guest` (2026-12-02): `account.guest` flag on human accounts (migration 42), `POST /auth/guest` (10/h per IP, no challenge), `POST /games/quick` + MCP `quick_game` (create → join → 3 normal bots → start), guests: 1 game, no login/MCP/admin, deleted by the game-over loop when gameless and idle `GUEST_IDLE_HOURS` (24). Menu "Play now" + "Playing as", game-over register note. Contract: realtime.md §9. Screenshots: /tmp/launch-guest/.
- [x] #8 First-game walkthrough + tooltips (Invest, Burn, Insurance, cooldowns, debt).
  - Branch `launch/guide` (2026-12-02): 6-step walkthrough (first visit, "seen" in localStorage, header How to play reopens), ⓘ tips on Actions/Invest/Sell/Burn/Balance from `rules.ts` constants (`game/guide.ts`); also Enter sends the online DM-request pitch (Shift+Enter = newline). Screenshots: /tmp/launch-guide/.
- [x] #9 Shareable invite links + public lobby list.
  - Branch `launch/invites` (2026-12-02): public `GET /games/public` (open lobbies, newest first, ≤ 50) + `GET /games/{id}/public` (invite card), no login, own per-IP bucket `limits::PUBLIC_LOBBIES`; no new MCP tool (list_games covers it). Lobby: invite link (Copy + native Share); link for non-members: card → join at once (logged in) / Play as guest / Log in then back + join; started → note + back. Online games lists open lobbies for everyone, every 10 s. Every lobby is public (no private toggle). Contract: realtime.md §10. Screenshots: /tmp/launch-invites/.
- [x] #10 "Connect your own AI agent" page: MCP config for Claude Desktop / Claude Code, tool list + key rules (from the NPC brief), shows whether MCP is on.
- [x] #12 docker compose + sample parcel data + CI + badge.

## #5 rule decision (the lead's pick; final numbers reported to the Coordinator)
- Burn markup 1.6 → **1.2** on the insured worth (worth − investment since the last burn), property still drops to 25%.
- **One insurance claim per ownership:** once you've burnt a property you can't burn it again while you own it; it resets when it changes hands (sale, auction, transfer, out player's release). Kills repair-then-reburn.
- Keep: the 2-game-hour wait after acquiring, the uninsured-investment rule, foreclosure/jail odds.
- Result: buy → wait 4 min → burn = +20% cash + a 25% burnt asset (≈ selling's +30%, with burn's upkeep and foreclosure downsides); repair-then-reburn by the same owner: impossible.

---

# Earlier backlog (webapp, 2026-11)

# Chat commands, stickers, auction invites, game actions (webapp)

Client-side only: every action changes the game **on this screen** (shared property store + player
balances). When the backend exists, the one `gameActions` module swaps its local updates for API calls.

## Game rules (from the user; numbers marked *assumed* need a yes/no)

| Action | Rule |
|---|---|
| Buy | Pay the property's worth (−10% if close by). Only properties nobody owns and not foreclosed. Needs enough balance. |
| Sell | Get **worth × 1.3** (30% profit). Property goes back on the market at its worth. |
| Burn | Get **worth × 1.6** (insurance, 60% profit). You keep it, burnt (burnt house image). *Assumed:* worth drops to 25% of what it was, and it can't be burnt again until repaired. |
| Foreclosure | Burning the same property **4+ times** risks foreclosure: the bank seizes it and it's off the market for good (no owner, no actions). *Assumed:* from the 4th burn on, a 50% chance per burn, and a foreclosed burn pays nothing. |
| Jail | From a player's **5th foreclosure** (across all their properties), each foreclosure has a chance of sending them to jail: **50%** at the 5th, **+15%** each foreclosure after that (65%, 80%, 95%, then 100%) until they're jailed (new player status "Jailed"). Jailed players can only **buy, invest and sell**: no burning, no auctions (holding one), no sitdowns (can't call one, can't be invited: greyed out in pickers). *Assumed:* jail lasts the rest of the game; chatting, `/dm`, `/status` and `/help` still work; transferring and bidding in others' auctions are blocked (not buy/invest/sell). |
| Invest (repair / renovate) | *Assumed:* invest in steps of $5,000; each $1 adds $1.25 to worth and to Vested. Investing in a burnt property repairs it (Intact); once Vested ≥ half its worth it's Enhanced. More renovation → higher worth → bigger Sell/Burn payouts. APY stays display-only. |
| Transfer | Give a property you own to another player (no payment). |
| Auction (/bid) | Your property, **public** or **private**. 60 s countdown; the other players place simulated bids. At the end the top bidder pays you and gets the property; no bids → nothing happens. Public: everyone sees every bid. Private (sealed): bidders see only their own bid; you, the seller, see all. |

Every public action (buy, sell, burn, foreclosure, transfer, auction start/result, sitdown) is also posted to **Recent news** (the feed becomes live state instead of sample data).

## Steps

- [x] 1. `gameActions`: one module for buy / sell / burn / invest / transfer / auction settle, updating the property store and player balances; Recent news becomes live state. Wire the right-panel buttons (Buy, Sell, Burn, Invest, Transfer) to it; Sell/Burn buttons show the real payout.
      Includes foreclosure counts per player and jail (blocked actions disabled with a "You're in jail" reason; Jailed badge in the left panel, scoreboard and pickers).
      → verify: in the browser, each button changes owner / balance / health / news correctly; `bun test` for the rules (payouts, foreclosure, jail, guards).
- [x] 2. Auction: countdown, simulated rival bids, settle at the end, public/private visibility, and an **Invite** button (player picker; "Invite sent to …" in the auction log).
      → verify: run an auction to the end in the browser; private hides rival bids from bidders.
- [x] 3. Shared message box for the direct chat and sitdown chat (same look and behaviour as today).
      → verify: both chats still send and reply.
      Done: `components/ui/chatComposer.tsx` (ChatMessage type: text / sticker / system with tone ok·error·info and visibility you·chat; ChatLog; ChatComposer). The draft is held by each window so it survives minimize.
      Verified (headless browser): DM + sitdown send, bot replies (sitdown replies name the sender), draft kept across minimize/restore.
- [x] 4. Command reader + autocomplete: `/transfer <address> to <name>`, `/bid <address> public|private`, `/dm <player>`, `/sitdown <player>, <player>…`, `/status <property>|<player>` (+ `all` to show it to everyone in that chat), `/buy`, `/sell`, `/burn`, `/help`. Suggestion list above the box: ↑/↓, Enter/Tab or click to pick, Esc to close; suggestions fit the current argument (on-market properties for /buy, yours for /sell /burn /bid /transfer, players for /dm /sitdown / "to").
      → verify: `bun test` for parsing (addresses with commas, multi-word names, errors); every command in the browser via keyboard and mouse.
      Done: pure parse/suggest/status cards in `game/commands.ts` (23 tests in `commands.test.ts`).
      Verified (headless browser, 63 checks): every command by keyboard (↑/↓ wrap, Enter, Tab, Esc) and mouse (click keeps focus); /help card, /status private + `all` first and last (shared card), /buy /sell /burn /transfer /bid (auction window opens) /dm /sitdown (window opens; min-players error), errors (unknown command, no match, wrong owner, rule refusal); commands never echoed, no bot reply.
- [x] 5. `:sticker`: emoji sticker picker; picking one sends it as a sticker message.
      → verify: in the browser, in both chat types.
      Verified: DM by mouse, sitdown by keyboard (2-D arrows, Enter), as the whole input and as the last word (earlier text kept), Esc closes; animations off under prefers-reduced-motion.
- [ ] 6. Final pass: type-check, `bun test`, full browser walkthrough; a second-model review of the diff.

## Review
- Steps 1–2 (lead): rules in `webapp/src/game/rules.ts` (22 `bun test` tests: payouts, foreclosure odds, jail odds, jail blocks, guards). One game state in `context/gameContext.tsx` (replaces PropertiesProvider; `useProperties()` unchanged); window openers in `context/uiActions.tsx`.
  Headless browser run: Invest → Sell (×1.3) → Buy (−10% nearby) → Burn (×1.6, burnt image, Burn disabled) → Invest (repaired, Enhanced) → Transfer via window; a public and a private auction at once ran 60 s with rival bids, invite, settlement; public bids in the news, private ones not; jail disables Auction/Burn/Transfer/sitdowns, keeps Invest/Sell. No runtime errors.

## Next (queued, 2026-11-11)
- [x] **Zoom to a property from the sidebar.** Clicking a property row in the left panel (My properties, On the market, Close by, any list that selects a property) zooms the Esri map to that property: to its parcel polygon (`goTo` the projected geometry, expanded a little, at least street zoom), or to its Latitude/Longitude point if the outline hasn't arrived yet. It stays inside the tri-state bounds and animates unless the user prefers reduced motion. Clicking on the map itself (which already selects) doesn't move the view.
      Start after the "Map parcel layer" worker lands: it's rewriting the map wiring in `App.tsx` and `src/map/`, which this builds on (selection → the layer's cached projected geometry by BBL).
      → verify: headless WebGL run: click each list row → the view centers on that parcel at street zoom, the parcel is highlighted, the right panel shows it; a row whose parcel has no outline yet zooms to its point; rapid clicks don't fight (each goTo interrupts the last).
      Done 2026-11-11: `PropertyLayer.extentOf(bbl)` + `selectFromList` in App.tsx (street zoom = scale 1:4,514, padding 1.5; reduced motion = no animation; AbortError swallowed). Verified headless (SwiftShader): every row of every list centred < 2 px, a row without an outline → its point, rapid clicks end on the last with no errors, wheel-zoom drift ~0 px.
- [x] **Blank map click deselects** (user, 2026-11-11): a click that hits no property clears the selection ("None selected."), Esc on the focused map too; a drag-pan keeps it; the view never moves.
- [x] **Dev market loop** (user, 2026-11-11): dev games only, every 10 s while in progress: +1–3 vacant listings from `GET /dev/properties?state=vacant`, −1–2 oldest unsold, cap 30, news, persisted in the stored deal; DEV menu "Market loop: on/off" + "Refresh market now". `game/devMarket.ts` (tested).
- [x] **Dev deal: one starting property each** (user bug, 2026-11-11: "I see two properties; I should only be owning one"): me exactly 1 (an intact one when possible), each bot ≤ 1 alphabetically, leftovers on the market keeping their health; an old stored deal is re-dealt.

- [ ] **"Invite to crew" button + invite window** (user, 2026-11-11). On the crew card in the left panel (Capo only), an "Invite to crew" button opens a floating invite window like the sitdown invite (player picker with checkboxes, Invite all, alphabetical) to invite several players at once: one `invite_to_crew` per pick, pending ones shown as pending; players already in the crew, out of the game, or already invited are disabled with the reason. Replaces "Invite players from Opponents (⋯ menu)" as the main way (keep the ⋯ menu item too). Start after the "Dev market loop + sidebar zoom" worker lands (it edits the left panel).

## Deferred (user, 2026-11-11)
- [ ] **Audio.** Sound effects (own actions + things aimed at you: DMs, invites, outbid; maybe a quiet cue for big public events like a Flip or game over), optional music (start on Play: browsers block autoplay). Store: SFX trimmed + loudness-normalised MP3 in `webapp/src/assets/audio/` behind one resolver (`src/data/sounds.ts`, like `pictures.ts`), music bundled now and moved to the Railway bucket with the photos later. Effects / Music volume + Mute in Settings (localStorage). The user sends files (any format; ffmpeg is installed) with the trigger for each. Only audio we have rights to (the show's theme and clips are copyrighted).
- [ ] **Character picker for agent seats (deferred: the user will decide after playing).** Both New game tabs show the character picker; the picked characters become reserved seats agents can join (`POST /games` takes the characters, the lobby shows "waiting for agent" seats, `join_game` only allows picked characters when any were picked). DEV tab = an online backend game with no time limit (replacing the local simulated dev game and the "No limit (dev)" option under Normal); the dev market loop would then run server-side every 10 s. Locally, test agents are spun up for exactly the picked characters.
