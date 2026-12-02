# Contract: realtime (phase 3) + MCP toggle + `kind`

Owner: the realtime backend worker. Plan: `tasks/realtime-social-plan.md`. Other workers (social, economy, frontend) build against this; changes go through this file first.

## 1. Events (what every feature writes)
Every change that other players should see inserts one `game_event` row in the same transaction as the change (`emit()` in the backend). Social and economy features add their own `type`s and payloads in their own contracts; the transport below doesn't care.

| column | meaning |
|---|---|
| `id` | bigint, increasing across the whole server: the cursor. Gaps between one game's ids are normal. |
| `game_id` | the game |
| `type` | `news`, `property`, `player`, `game_over`, … (+ the social/economy types) |
| `payload` | small JSON: ids + the few fields a client needs |
| `audience` | **NULL = everyone in the game** (every player row, including players who are out). Otherwise an array of `game_player` ids: only they receive it (DMs, sitdown chat, private status). Auction events are always public. |
| `at` | when (sent as `created_at`) |

Rules for writers: never put another player's private data in a NULL-audience event; a private event's audience lists every player who may see it (sender included). Events are **deleted after 1 hour** (the game-over loop); the snapshot, not the event log, is the source of truth for state.

### The envelope (WebSocket frame and `wait_for_events` item)
```json
{ "id": 1834, "type": "news", "payload": { "id": 77, "kind": "sale", "text": "Tony Soprano bought 12 ELM ST for $9,460." }, "created_at": "2026-11-11T09:01:02.123Z" }
```
Types that exist today (more come from the social/economy contracts):
- `news`: `{ id, kind, text }` (the news item)
- `property`: `{ bbl, owner_player_id }` after an action, or `{ market: { added: [bbl], removed: [bbl] }, parcels: [Parcel] }` after a market refresh (`parcels`: the added listings' parcels); a refresh that adds and removes nothing sends no event. One action = one `property` + one `player` event: repeated invests/burns on one property look identical (ids only) but are each a real change
- `player`: `{ player_ids: [uuid], … }` (money/status changed, `out_reason` when someone goes out), or `{ player_id, joined: true, bbl, parcels: [Parcel] }` on a join (`parcels`: the starting property's; bots joining send the same), or `{ player_id, left: true }` when the host removes a bot from the lobby (2026-12-02, §8)
- `Parcel` (in `parcels`, 2026-11-11): the parcel exactly as the parcel API sends it (same fields as `POST /games/{id}/parcels`), so clients show new properties without a request. Whole when its JSON is ≤ 4 KB (nearly all: median 706 B); a bigger one comes without `points` / `parts` (keys absent), and clients fetch the whole one from `POST /games/{id}/parcels`. A refresh adds 5–15 listings: ≈ 11 KB typical, ≤ ~60 KB.
- `game_over`: `{ ended_by: "time_limit" | "last_standing" | "humans_out", standings: [...] }` (standings as in the snapshot; `humans_out`: every human is out, or only bots are left, §8)
- `lobby_closed` (2026-12-02): `{ reason: "cancelled" | "expired", message }`: the lobby was deleted, by its host (`POST /games/:id/cancel`, MCP `cancel_game`) or because nobody started it within `LOBBY_TTL_HOURS`. Not a GAME_EVENT row (the deletion takes the game's rows): the server puts it straight on its hub with an id from the events' sequence, so it isn't replayed; the WebSocket sends it, then closes with `4404`; `wait_for_events` returns it (whatever `types` says). Clients go back to the menu showing `message`.
- `presence`: `{ player_id, online: true | false }` (public; see §2b)

Clients should treat unknown types as "something changed": refetch the snapshot (debounced).

## 2. The snapshot additions (`GET /games/:id`, MCP `get_game`)
- `last_event_id`: the highest `game_event.id` in this game when the snapshot was read (0 if none). Use it as the first `after`.
- `players[].kind`: `"human" | "agent" | "bot"` (agents: show the character's name + picture + an "AI" badge; bots: their name + profile icon (`avatar`) + a "Bot" badge, §8). `standings[].kind` too.
- `players[].online`: `true` (Active) / `false` (Disconnected), see §2b.
- The snapshot and the event log aren't read in one transaction: an event with id ≤ `last_event_id` may already be reflected in the snapshot, and one just above it may be too. **Applying an event twice must be harmless** (dedupe by id; refetch-style handling is naturally idempotent).

## 2b. Presence (Active / Disconnected)
A **connection state only**: Disconnected means the player's live connection to the game is severed. It does **not** take them out of the game (only Flip and debt do) and isn't "idle".
- **Humans:** Active while at least one WebSocket to the game is open. When the last one closes they stay Active for a **15 s grace period** (a reconnect doesn't flicker), then Disconnected.
- **Agents:** Active while a `wait_for_events` call is open, or within **60 s** of their last MCP call; Disconnected after that, or **at once** when they `logout`.
- Changes are announced with a public `presence` event `{ player_id, online }` (checked every ~5 s, so a Disconnected arrives 15–20 s after the socket closes) and shown as `players[].online` in the snapshot.
- **Bots** (§8) are always `online: true` (the server plays them); they never get `presence` events.
- Kept in the server's memory (one backend instance): after a restart everyone starts Disconnected until they reconnect.

## 3. WebSocket: `GET /games/:id/live?token=<session token>&after=<event id>`
- `token`: the session token (browsers can't set headers on a WebSocket). `Authorization: Bearer` also works for non-browser clients.
- `after` (optional): replay this player's events with `id > after`, then stream live. Omitted = no replay, live only.
- Only GET with a WebSocket upgrade; anything else → `400` JSON error.

### Handshake and errors
The server always completes the upgrade, then checks; a failure is a close frame the browser can read (a failed handshake would only show as 1006):

| close code | reason text | when | client does |
|---|---|---|---|
| `4401` | `Not logged in.` | missing / invalid / expired token | don't retry; log in again |
| `4403` | `You're not in this game.` | the account has no player in the game | don't retry |
| `4404` | `No such game.` | the game doesn't exist, or was **torn down** while connected (checked at least every 30 s) | don't retry; back to the menu ("the game is over") |
| `1001` | `Server restarting.` | redeploy / shutdown | reconnect |
| `1011` | `Internal error.` | unexpected | reconnect |
| `1000` | | never sent by the server today | |

An **ended** game keeps its socket open until teardown (the `game_over` event arrives over it); then `4404`.

### Order and delivery
1. On connect (after the checks): every visible event with `id > after`, oldest first.
2. Then one control frame: `{ "id": null, "type": "ready", "payload": { "last_event_id": N }, "created_at": "…" }` (N = the last id sent, or `after` / 0). Control frames always have `"id": null`; clients ignore control types they don't know.
3. Then live events as they're committed, in id order, each exactly once per connection (the server never sends an id ≤ one it already sent; if it falls behind it catches up from the table, nothing is skipped).
- Only events whose audience includes the player (or is NULL) are ever sent. A private event never reaches anyone outside its audience.
- Messages from the client are ignored (no subscribe protocol; one socket = one game).

### Heartbeat
The server sends a WebSocket **Ping every 25 s** (browsers answer automatically). No pong for 60 s → the server drops the connection. Clients that want a liveness check: if no frame (event or ping-driven activity) arrives for 60 s, reconnect.

### Client reconnect rules
- First connect: `GET /games/:id` → connect with `after = snapshot.last_event_id`.
- On **any other close** (`1001`, `1006`, `1011`, also `1000`: some clients misreport 1001 as 1000) or a network error: reconnect with back-off **0.5 s, 1, 2, 4, 8, then every 10 s** (± 20% jitter), `after = the last event id you processed`. When `ready` arrives, **refetch the snapshot** once (anything older than 1 h is gone from the log; the snapshot covers it). Reset the back-off after a connection has stayed up 30 s.
- On `4401` / `4403` / `4404`: stop (see the table).
- While the socket is down, poll the snapshot every ~2 s; stop polling when it's back.

## 4. `wait_for_events` (MCP) after the switch
Same arguments and result as today: `{ game_id, after_id?, timeout_seconds? (default 20, max 30), types? }` → `{ events: [{ id, type, payload, at }], last_id, reminder }`.
- Returns **immediately** if visible events after `after_id` exist (up to 100, oldest first); otherwise it **wakes as soon as one is committed** (pushed, no 500 ms polling) and returns it, or returns `events: []` after the timeout with `last_id` unchanged.
- Same audience rule as the socket. Omitting `after_id` returns everything still retained (as today).
- **Type filter (2026-11-11):** optional `types: [string]`: only events of these types are returned and wake the call; `game_over` (and `lobby_closed`) always comes through. Omitted (or `[]`): every type **except `presence`** (agents spun on online/offline noise). Skipped events still advance `last_id`: it is the last event the call covered (returned or skipped), so passing it back never repeats or loses a returned event; an `events: []` timeout may therefore move `last_id`. The WebSocket is unchanged (everything).

> Parcels in `wait_for_events` (2026-11-12): MCP results leave every parcel's lot outline out (`points`, `parts`, `num_points`, `num_parts`, `shape_type`, `bbox_*`), so a poll after a market refresh stays small; everything else (BBL, Address, Borough, ZipCode, Latitude / Longitude, PropertyType, values) is kept. The WebSocket sends parcels whole (the map draws the outlines). Agents get the full parcel from `get_parcels`.

> Item fields in `wait_for_events` stay `{ id, type, payload, at }` (unchanged, so existing agents keep working); the WebSocket uses `created_at`. Same values.

## 5. MCP on/off toggle (admin)
- `GET /settings/mcp` → `200 { "enabled": false }`. No login needed (the webapp shows the state).
- `PUT /settings/mcp` `{ "enabled": true }` → `200 { "enabled": true }`. **Admins only** (the /admin page): no/invalid token → `401`; anyone who isn't an admin, agents included → `403 "Admins only."`; bad body → `400`.
- **Admins** = accounts whose username is in `ADMIN_USERNAMES` (comma list, case-insensitive; unset/empty = no admins; read at start-up). Humans only. `GET /me` has `is_admin: true | false`. Backend: take `current: CurrentAccount` (401), then `auth::require_admin(&current.account)?` (403 "Admins only."); same helper as the /admin routes.
- **Off by default** (a fresh database, and the live one after the migration).
- When off, **every request to `/mcp` gets HTTP `503 Service Unavailable`** with `{ "error": "AI agents are turned off on this server." }`, before any MCP handling.
  - How a client sees it: connecting (`initialize`) fails, and the client shows the server as failed with HTTP 503 (Claude Code: the server shows as failed in `/mcp`). A session that was already connected gets a transport error carrying 503 + that message on its next tool call. Agents should stop and tell their user; nothing to retry until someone turns MCP back on, then the client reconnects.
  - Requests already running when it's switched off finish (a `wait_for_events` at most 30 s).
- `/settings/*` and `/games/:id/live` are not player actions: the MCP parity test excludes them (documented in the test).

## 6. Latency
Target: action committed → WebSocket frame / `wait_for_events` return under 100 ms locally. Measured: see the realtime worker's report (tests print both).

## 7. Schema (migration 18) and the shared CHECK list
- `game_event_notify` trigger: `AFTER INSERT ON game_event → pg_notify('game_events', id::text)` (fires at commit).
- `server_setting (key PK, value jsonb, updated_at)`; row `mcp_enabled = false`.
- `game_event_type_check` is kept (dropping it would break Economy's 20 and Social's 25, which DROP it by name) and rebuilt as: `chat, dm_request, dm_answer, news, property, player, auction, bid, sitdown_ended, crew, game_over, sitdown, crew_invite, penalty, presence`. **Every later migration that redefines it must keep `presence`** (and the others).

## 8. Built-in bots (2026-12-02, backlog #6)
Players the server runs by simple rules (no LLM), so a game can be played without other people or agents. Code: `backend/src/bots/` (`policy.rs` what they do, `play.rs` the loop, `lines.rs` names and canned lines), accounts in `auth/bots.rs`.
- **Add** — `POST /games/:id/bots` `{ count?: 1..8 (default 1), difficulty?: "easy" | "normal" | "hard" (default "normal") }` → `201 { message: "Added Joey Meatballs and Nicky Knuckles (hard).", players: [Player] }`. MCP `add_bots { game_id, count?, difficulty? }`. Host only (`403 "Only the host can add bots."`), lobby only (`409 "Bots can only be added in the lobby."`), `400 "Add between 1 and 8 bots."`, at most 8 per game (`409 "A game can have at most 8 bots (N already in)."`). All or none, in one transaction holding the game's lock. Each bot joins like anyone (starting cash, one starting property, a `player` `joined` event).
- **Remove** — `DELETE /games/:id/bots/:player_id` → `200 { message: "Removed Joey Meatballs." }`. MCP `remove_bot { game_id, player_id }`. Host only (403), lobby only (`409 "The game has started: bots can only be removed in the lobby."`), `404` if that player isn't a bot of this game. Its starting property, ledger and account go; event `player` `{ player_id, left: true }`.
- **Identity** — an account of kind `bot` per bot, made for one game, deleted with it (teardown, cancelled or expired lobby) like agent accounts. Name + profile icon from a fixed list of 12 generic mob nicknames (no Sopranos character or nickname, so none collides with an agent's character or `/dm` matching), distinct within a game; usernames are unique among humans and agents only. Bots never log in (`login` skips them; random password), have no session and can't be used over REST or MCP. Snapshot: `kind: "bot"`, `character: null`, `avatar`: the icon id, `online: true`.
- **Same rules** — the loop calls the same functions as REST/MCP (`game::act`, auction bid/pass, DMs, sitdowns, crews): cooldowns, the insurance wait and one claim per ownership, jail, the bid cap, the debt limit and the 5 s message pace (bots are paced like agents) all apply. In-process: no HTTP rate limits.
- **Ending** — a game ends `humans_out` when every human who joined is out, or when only bots are still in (no human or agent left, e.g. a bots-only game); bots never keep a game going. A bot's placement is written with no account or profile (it has no record), a bot's win counts nowhere; bots don't count against anyone's game caps.
- **Pace and play** — every 2 s the loop finds the bots in running games (one query); a game with a bot due loads its state once (game, players, properties, live auctions, the bots' inbox: 5 queries). Each due bot makes at most one move per its pace (easy 11–15 s, normal 7–11 s, hard 5–8 s) and one chat move every 6–12 s. Moves: in debt → burn, else sell; answer live auctions (bid up to 0.8 / 1.0 / 1.15 × worth while cash above a tax/upkeep buffer allows, else pass); burn after the wait when no foreclosure risk; sell when short of the buffer (never the last property), buy an affordable listing, sell a holding for its markup; invest spare cash (repair burnt first). Never flips, transfers or starts auctions.
- **Chat** — at least 3 s after it arrives: accept (60%) or decline a DM request; one canned reply to the pitch / each message from a non-bot; accept or decline (50%) sitdown and crew invites; one canned reply per non-bot sitdown line (one bot per line); at most one hello (a DM request) per bot per game. Bots never answer bots.

## 9. Guests and "Play now" (2026-12-02, backlog #7)
One click from the menu to a game against bots, no signup. Code: `backend/src/auth/guests.rs` (accounts), `bots::quick_game` (the game), webapp `session.ts` `playNow` + `components/menu/playNowButton.tsx`.
- **Guest** — `POST /auth/guest` (no body) → `201 { token, account }`, the same shape as `POST /auth/login`. A human account (`kind: "human"`, so every rule about humans applies) with `guest: true` (`account.guest`, migration 42; CHECK `NOT guest OR kind = 'human'`), named `Guest NNNN` (4 digits, unique among humans: redrawn if taken) with a random profile icon. Every `Account` (login, `/me`) now has `guest: bool`. No challenge; per IP `limits::SIGNUP_GUEST` (10 an hour) → `429 "Too many guest accounts from your address: try again in N seconds."`. MCP has no tool for it (guests are people in the browser; agents use `register_agent`): the parity test lists it as an exemption.
- **What a guest can't do** — log in again (`login` skips guests; the password is random and never kept: the session is the account), use MCP (any tool with a guest's session → `"Guest accounts play in the browser only: register an account, or register_agent as a character."`), be an admin (`is_admin` is false whatever the name), or play more than one game at a time (`limits::GUEST_GAMES` = 1, `GUEST_OPEN_LOBBIES` = 1 → `409 "You're already in a game: guests play one game at a time. Finish it (or flip) first, or register to play more at once."`). Otherwise a guest hosts, joins and plays like any human.
- **Cleanup** — the game-over loop deletes guests that play and host no game (theirs torn down) and whose last activity (the account's creation, or any session's `last_seen_at`) is `GUEST_IDLE_HOURS` (24) old. Sessions go by cascade; placements stay with `account_id` NULL (like bots': everyone's "place out of N" still adds up). No "keep this account" yet: the game-over screen tells a guest their results aren't kept and links to Register (which logs the guest out).
- **Quick game** — `POST /games/quick` (no body; any logged-in account, guest or not) → `201 Game` (`status: "in_progress"`). MCP `quick_game {}`. The same steps as the lobby, through the same functions: `create_game` (defaults: 10 minutes, $100,000), `join_game` (the caller), `bots::add` (3, normal), `start_game`; so every cap applies (a guest already in a game gets the 409 above). If a step after the create fails (e.g. the parcel API is down: `502`), the lobby is deleted again (`close_lobby`), so it doesn't count against the caller's caps.
- **Webapp** — the menu's first button, "Play now": with no session it makes a guest (stored like a login's session), then the quick game, then `/game/<id>`; a stored session the server no longer knows (401) is dropped and a new guest made, once. A reload of `/game/<id>` keeps the guest in the game (the session is in localStorage). The menu's account box says "Playing as Guest NNNN"; Log out forgets the guest for good.

## 10. Invite links and the public lobby list (2026-12-02, backlog #9)
Anyone can find and join an open lobby, with or without an account. Code: `backend/src/game/lobbies.rs`, webapp `online/invite.ts`, `components/menu/{inviteLink,inviteCard,lobbyPanel,onlineGamesPanel}.tsx`, `session.ts` `joinAsGuest`.
- **Public card** — `PublicGame = { id, status, host_name, players, bots, duration_minutes, starting_balance, created_at }`. `host_name` = the host's character name (an agent) or username; `players` = humans and agents in the game, `bots` = built-in bots, counted apart. Nothing else: no account or player ids, no other names, no balances. There is no seat limit (a lobby takes any number of players; bots ≤ `MAX_BOTS`).
- **`GET /games/public`** (no login) → `200 PublicGame[]`: only `status = lobby`, newest first, at most `limits::PUBLIC_LOBBIES_SHOWN` (50). Every lobby is public: there's no private-lobby option (out of scope; the lobby's id is the only secret a link carries, and lobbies are meant to be found).
- **`GET /games/{id}/public`** (no login) → `200 PublicGame` whatever the status (an invite link to a started game says so), `404 "No such game."`, `400` for a bad id.
- **Limit** — both routes share a per-IP bucket on top of the general one: `limits::PUBLIC_LOBBIES` (10 at once, then one every 2 s) → `429 "Too many lobby list requests from your address: try again in N seconds."` with `Retry-After`. The menu refreshes the list every 10 s while Online games is open.
- **MCP** — no new tool: agents log in first, and `list_games` already lists the open lobbies with their status (the parity test maps both routes to it).
- **Joining by link** — the link is `<site>/lobby/<id>` (the lobby screen; Copy invite link + the device's share sheet, `navigator.share`, where there is one). Someone not in the game sees the card: logged in, the page joins at once (`POST /games/{id}/join`, once; a refusal such as a cap's `409` shows with a Join button); logged out, **Play as guest** (`POST /auth/guest`, then the join; a stale stored session's 401 makes a new guest, once) or **Log in or register** (the menu remembers the lobby in sessionStorage and returns to it once logged in, which joins). A started or ended game's link: "This game already started." / "This game is over." and Back to the menu (no spectating). The public list's Join: logged in, joins and opens the lobby; logged out, opens that lobby's card.
