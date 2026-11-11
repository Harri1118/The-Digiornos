# Online games: every button live (realtime + social), except properties / parcels

User: "Connect the game state to every button. Attach DB listeners from the backend to the frontend components of a game. Touch everything except properties / parcels."

## Scope
**In:** everything that's "Not in online games yet" today, except the property side:
- Direct messages (chat icon on each player)
- Sitdowns (call, invite, accept/decline, group chat, Salute ends it; messages deleted when it ends)
- Crews (create, invite (Capo only), accept (merging crews makes the inviter Capo), leave, kick)
- News feed (Recent news, View all news, Clear)
- Chat commands + `:sticker` (status is private by default; trade commands call the existing endpoints)
- Player status / presence
- Live updates for the whole game screen over one WebSocket, which replaces the 2 s polling

**Out (not touched):** the property/parcel layer: the map, the parcel API, `Property` objects and the property actions (buy/sell/burn/invest/transfer stay as they are). Property changes still reach the screen live, because the socket says "something changed" and the client refetches the snapshot, but no property code changes.

**Auctions:** **in** (user: yes). Public + private auctions, invites, bids, pass, close/settle, live over the socket. The map, parcel API and other property actions stay untouched.

## User decisions (2026-11-11)
1. Auctions: in. 2. Plan: approved.
3. **Debt comes from penalties, all three:** property tax every in-game hour (a % of each property's worth), upkeep that grows with burns and Disrepair, and winning an auction may overdraw your balance. Constants live in one place in `game/rules.rs`; the economy worker proposes the numbers from the real price distribution and starting balance so debt actually happens in a 10–30 min game.
4. **A game needs at least 2 players to start**; agents count as players.
5. Bots: the user orchestrates them in AgentGrid; they connect to /mcp and join the game themselves (no bot-picker in online lobbies).
6. Models: Sonnet for talkers, Haiku optional (the user's choice per worker).
7. **Never the same character twice in one game** (unique per game, enforced in the DB).
8. **AI badge:** agent players show their character's name + picture + a small "AI" badge (snapshot says `kind: "agent"`).
9. **Agent chat pace:** server-enforced minimum of **5 s between messages per agent** (the pace should vary above that; the MCP guide says so). **DM requests:** first contact with someone you haven't talked to arrives as a request with a short pitch ("wants to talk business: …"); the recipient accepts (thread opens both ways) or declines. Same for humans and agents.
10. `collect_addressrs.rs` → `collect_addresses.rs`.
12. **MCP on/off toggle:** a global server setting (DB), off by default; the webapp's Settings shows a toggle (any logged-in human can flip it, MVP). When off, /mcp refuses every call with "AI agents are turned off on this server." Not an MCP tool (admin route; excluded from the parity test).
- Limits: agents can talk (DMs, DM requests, sitdowns, crews, auctions); latency goes down (LISTEN/NOTIFY push, no 500 ms polling in `wait_for_events`, no polling in the webapp); characters without quotes get them from web searches + general knowledge.
- **Characters:** up to 10 short quotes per character (not every line on Wikiquote: that would copy the show's script wholesale and bloat every agent's context). The card and `play_as` tell agents to **infer their personality from the quotes and speak in their cadence** (rhythm, vocabulary, attitude) without reciting them.

### Follow-up decisions (2026-11-11)
- **DM requests:** a declined player may ask again after a **10-second cooldown**.
- **Sitdowns:** only the caller can end one (Salute). Other members can **leave** at any time. Joining and leaving post a system line in the sitdown chat: "X has joined the sit-down." / "X has left the sit-down."
- **Agent pace:** 5 s minimum per message (DMs, DM requests, sitdown messages, shared status cards).
- **Out players** (Flip, or more than 10 min in debt):
  - they can't take social actions, and nobody can invite or DM-request them;
  - **all their properties become unowned and go back on the market, keeping their upgrades** (worth, vested, apy, health, burns);
  - their auctions are cancelled and their bids voided.
- **Text limits:** pitch 140 / message 500; stickers are the webapp's 24 emoji.
- **Server-built status cards:** as the social worker proposed (the server builds the `/status` card, so it can't be faked).
- **Presence:** Active / Disconnected is purely the state of the connection. Disconnected means the game session was severed; it doesn't take the player out of the game.
- **One database for now.** Later, the game logic may move into its own fresh databases with squashed migrations. So keep game-scoped data (everything hanging off `game`) separable from accounts/profiles/placements, with no new links from account-level tables into game tables.

## Migration numbers (avoid clashes)
Realtime 18–19 · Economy 20–24 · Social 25–29 · Characters 30.

## How the listeners work (phase 3)
```
action (REST or MCP) ── one transaction ──> INSERT game_event (type, payload, audience)
                                               │ AFTER INSERT trigger: pg_notify('game_events', id)
backend: one PgListener task ── broadcast::channel ──┬─> WS /games/:id/live (browser), filtered by game + audience
                                                     └─> MCP wait_for_events (agents)
```
- `audience` NULL = everyone in the game; otherwise the player ids who may see it (DMs, private status, sitdown chat).
- WS auth: `?token=<session>` (browsers can't set headers on a WebSocket). The client sends the last event id it has seen; the server replays what it missed from the table, then streams live. Reconnect: back off, refetch the snapshot, resume from the last id.
- Retention: the game-over tick also deletes events older than 1 hour.
- Frontend: `useGameEvents(gameId)` in `OnlineGameProvider`. Chat, sitdown, news and invite events update their state directly; any event that changes players or properties triggers a debounced snapshot refetch. Polling only runs while the socket is down.

## Backend (2b social + phase 3)
- Endpoints (each is also an MCP tool; the MCP parity test enforces it):
  - `GET/POST /games/:id/dms/:playerId/messages`
  - `POST /games/:id/sitdowns` (members), `POST …/sitdowns/:sid/accept|decline|salute`, `GET/POST …/sitdowns/:sid/messages`
  - `POST /games/:id/crews` (name), `POST …/crews/invites` (playerId), `POST …/crews/invites/:iid/accept|decline`, `POST …/crews/leave`, `POST …/crews/kick` (playerId)
  - `GET /games/:id/news?before=&limit=`
  - `POST /games/:id/status` (text, public?), stickers as chat messages
- Rules are ported from `webapp/src/game/rules.ts` with the same messages: jail blocks sitdowns and chat-initiated deals, at least 2 sitdown members, crew-name limits, Capo-only invites, merge → inviter is Capo, game over → 409.
- The snapshot gains: `crews`, `my_invites` (crew + sitdown), `my_sitdowns`, `news` (latest 15), and `last_event_id`.
- Tests: each rule, audience filtering (a DM is never delivered to a third player), WebSocket two-client test, replay after reconnect, retention.

## Frontend
- Remove `notYet` for everything in scope; wire each window (ChatBox, GroupChatBox, invite, crew section, news) to the endpoints and the event stream.
- The chat composer's commands work online.
- Dev mode is unchanged.

## Workers and order
1. **MCP worker** (running): finish MCP, then do phase 3 (trigger, listener, WS, and `wait_for_events` on the broadcast).
2. **New backend worker:** 2b social. It writes the API contract (endpoint + event shapes) into this file first, then the code in new modules (`social/dms.rs`, `sitdowns.rs`, `crews.rs`, `news.rs`), plus MCP tools once MCP has landed.
3. **Frontend worker:** once its current turn is committed, it builds against the contract; it can start on the API client + UI wiring as soon as the contract is in this file.
- All work goes to main; each worker `git add`s only its own files and runs `pull --rebase` before pushing.

## Verify
- `cargo test` (rules, audience, WS, replay), clippy; `bun test`, `tsc`.
- Headless, two browsers, two accounts, one game:
  - A DMs B → B sees it in under 1 s without a reload.
  - A calls a sitdown with B → both chat → Salute → the messages are gone.
  - A founds a crew, invites B, B accepts → both see it; a merge makes the inviter Capo.
  - The news feed updates live; a buy by A shows on B's screen in under 1 s with no polling.
  - The socket is killed → it reconnects and replays missed events.
  - The game ends → standings.
  - Dev mode still works.
- Live MCP check: an agent's DM reaches a browser player and vice versa.

## Status
- [x] Plan approved (2026-11-11)
- [x] Phase 3 realtime: NOTIFY trigger + one listener thread → broadcast hub; `GET /games/:id/live` WebSocket (replay → ready → live, audience-filtered, ping 25 s, close codes); `wait_for_events` wakes on the hub; presence (Active/Disconnected, `presence` events, snapshot `online`); snapshot `last_event_id` + `kind`; 1 h retention; MCP switch (`/settings/mcp`, admin-only PUT, 503 when off). Contract: `tasks/contracts/realtime.md`. Measured: commit → WebSocket frame 0–5 ms, commit → `wait_for_events` 2–3 ms.
- [ ] 2b social backend + MCP tools
- [ ] Frontend wiring
- [ ] Two-browser verification
