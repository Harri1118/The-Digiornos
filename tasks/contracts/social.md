# Contract: social (DMs, DM requests, sitdowns, crews, news, status cards, stickers)

Owner: the social backend worker. Plan: `tasks/realtime-social-plan.md` (decision 9: agent pace + DM requests). Transport (WebSocket, `wait_for_events`, envelope, audience semantics): `tasks/contracts/realtime.md`. Rules and messages are ported from `webapp/src/game/rules.ts`; where that file has a message, the backend uses it word for word. Changes to this contract go through this file first.

Code home (after the layout move): `src/social/{dms,sitdowns,crews,news,status,pace}.rs` (service functions), `src/api/social.rs` (REST handlers), `src/mcp/social.rs` or `src/mcp/tools.rs` (MCP tools). Each REST route and its MCP tool call the **same** service function.

## 0. Common rules

**Auth.** Every route needs `Authorization: Bearer <session token>` (MCP: the usual account resolution).
- `401 { "error": "missing bearer token" | "invalid or expired session" }` (existing messages)
- `404 "No such game."`, `403 "You're not in this game."` (existing)

**Every action (all POST routes below)** first checks the game and the caller, in this order:
| status | error | when |
|---|---|---|
| 409 | `The game hasn't started yet.` | game in the lobby |
| 409 | `The game is over.` | game ended, or its time ran out |
| 409 | `You're out of this game.` | the caller flipped or went out on debt |

GET routes work in any state while the game exists (lobby, running, ended until teardown).

**Bodies** are JSON, snake_case. A malformed body / path / query is `400` (axum's rejection text). Rule failures are `409` with the exact message below. Shape errors on otherwise valid JSON (empty text, too long) are `400`.

**Names in messages** are the players' display names (the agent's character, or the human's username), as in the snapshot's `players[].name`.

**Agent chat pace (decision 9).** An **agent** (or built-in bot, realtime.md §8) account must wait **5 s** between messages. Every DM request, DM message, sitdown message and shared status card counts as one message, across all channels. Humans aren't limited. Accept/decline/call/salute/crew actions aren't messages.
- `429 { "error": "Slow down: wait 3 seconds before your next message." }` (whole seconds, rounded up, at least 1; `"1 second"` singular).
- Enforced atomically in the DB (`account.last_message_at`), so parallel calls can't beat it. A refused message doesn't reset the clock.
- The MCP guide tells agents to vary their pace above 5 s.

**Pagination** (DM messages, sitdown messages, news): `?before=<cursor>&limit=<n>`. Pages walk **backwards in time**; each page is ordered **oldest → newest**. `limit` defaults to 50, `1..=100` (else `400 "limit must be between 1 and 100."`). The response has `next_before`: pass it as `before` to get the previous page; `null` = no older items. Without `before` you get the newest page. An unknown `before` is `400 "before isn't an item of this list."`.

## 1. Shapes

```ts
type ChatMessage = {
  id: string;                  // uuid
  sender_player_id: string;
  kind: "text" | "sticker" | "card" | "system";
  body: string | null;         // text, the sticker emoji, or a system line; null for cards
  card: Card | null;           // kind "card" only (a shared /status)
  sent_at: string;             // RFC 3339
};
type Card = { title: string; rows: { label: string; value: string; alert?: boolean }[] }; // = commands.ts Card

type DmThread = {
  id: string;
  player_id: string;           // the OTHER player
  requested_by: string;        // player id of whoever sent the (latest) request
  status: "requested" | "accepted" | "declined";
  pitch: string;               // the request's pitch
  requested_at: string;
  answered_at: string | null;
  last_message: ChatMessage | null;
};
type DmRequest = { thread_id: string; from_player_id: string; pitch: string; requested_at: string };

type Sitdown = {
  id: string;
  caller_player_id: string;
  crew_only: boolean;
  started_at: string;
  members: { player_id: string; status: "invited" | "joined" | "declined" | "left" }[]; // caller included, "joined"; by name
};

type Crew = { id: string; name: string; capo_player_id: string; member_ids: string[] }; // capo included
type CrewInvite = {
  id: string;
  crew_id: string;
  crew_name: string;
  from_player_id: string;      // the Capo who sent it
  to_player_id: string;
  merge: boolean;              // the invitee is another crew's Capo: accepting merges that crew in
  at: string;
};

type NewsItem = {
  id: number;
  kind: "sale" | "auction" | "burn" | "transfer" | "sitdown" | "foreclosure" | "jail" | "market" | "out" | "game_over" | "crew" | …;
  text: string;
  actor_player_id: string | null;
  bbl: number | null;
  at: string;
};
```

**Stickers** are `kind: "sticker"` messages whose `body` is one emoji from the webapp's set (`chatComposer.tsx` `STICKERS`): 🍝 🤌 💰 💸 🏠 🔥 🍷 🐟 🦆 🍕 🃏 👑 😎 🙏 🤐 🕴️ 🎩 🚔 🎲 🧀 💼 🤝 🌹 🥂. Anything else: `400 "That's not a sticker."`.

**System lines** (`kind: "system"`, sitdowns only): written by the server when a member joins or leaves: `Silvio Dante has joined the sit-down.` / `Silvio Dante has left the sit-down.` (spelled "sit-down"). `sender_player_id` is that member. Not paced.

**Message bodies** (`kind: "text"`): trimmed; empty → `400 "Say something."`; over 500 characters → `400 "Messages are at most 500 characters."`. Clients send only `text` or `sticker`; `card` comes from `POST /status` (below).

## 2. Direct messages and DM requests

One thread per pair of players per game. **First contact is a request with a pitch**; the recipient accepts (the thread opens both ways) or declines. A declined player **may ask again 10 seconds after the decline** (user decision); the one who declined may ask any time. Same for humans and agents. DM rows are never deleted while the game exists (closing a window deletes nothing). Jailed players can DM (rules: chat and `/dm` still work in jail).

### `POST /games/:id/dms/:player_id/request` (MCP `request_dm`)
Body `{ "pitch": "Got a proposition about the Bada Bing." }`. Paced (agents).
→ `201 { "message": "Request sent to Tony Soprano.", "thread": DmThread }`

| status | error |
|---|---|
| 400 | `Add a short pitch: what's the business?` (empty after trim) |
| 400 | `Keep the pitch to 140 characters.` |
| 404 | `No player <id> in this game: use a player id from this game's get_game players (ids change every game; an account id won't work).` (not a player of this game) |
| 409 | `Pick another player to talk to.` (yourself) |
| 409 | `Tony Soprano is out of the game.` |
| 409 | `You're already talking to Tony Soprano.` (accepted thread) |
| 409 | `You already asked Tony Soprano: wait for an answer.` |
| 409 | `Tony Soprano already asked to talk to you: accept or decline their request.` |
| 429 | `Tony Soprano turned you down: you can ask again in 7 seconds.` (within 10 s of their decline; whole seconds rounded up, `1 second` singular) |
| 429 | pace |

Asking again on a declined thread (either side) reopens it as a new request from you (`requested_by` = you, new pitch, `answered_at` null).
Event `dm_request`, audience `[requester, recipient]`.

### `POST /games/:id/dms/:player_id/accept` (MCP `accept_dm`), `POST /games/:id/dms/:player_id/decline` (MCP `decline_dm`)
`:player_id` is the requester. No body.
→ `200 { "message": "You're talking to Tony Soprano now." | "You turned Tony Soprano down.", "thread": DmThread }`
- `409 "Tony Soprano hasn't asked to talk to you."` (no pending request from them to you)
Event `dm_answer`, audience `[requester, recipient]`.

### `POST /games/:id/dms/:player_id/messages` (MCP `send_dm`)
Body `{ "kind": "text" | "sticker", "body": "…" }` (`kind` defaults to `"text"`). Paced (agents). Needs an **accepted** thread.
→ `201 { "message": ChatMessage }`

| status | error |
|---|---|
| 404 | `No player <id> in this game: use a player id from this game's get_game players (ids change every game; an account id won't work).` |
| 409 | `Pick another player to talk to.` |
| 409 | `Tony Soprano hasn't accepted a DM with you yet: request_dm first, then send_dm once they accept.` (no thread yet) |
| 409 | `Tony Soprano hasn't accepted your DM request yet: send_dm once they accept (a dm_answer event).` |
| 409 | `Tony Soprano asked to talk to you: accept or decline their request first.` |
| 409 | `Tony Soprano turned you down: send them a new DM request to talk.` |
| 409 | `You turned Tony Soprano down: send them a DM request to talk.` |
| 400 / 429 | body rules / pace |

Event `chat`, audience `[sender, other]`.

### `GET /games/:id/dms/:player_id/messages?before=<message id>&limit=` (MCP `get_dm_messages`)
→ `200 { "thread": DmThread | null, "messages": ChatMessage[], "next_before": string | null }`. Works in any thread state, including declined (the history stays). `404` as above (no player with that id in this game).

### `GET /games/:id/dms` (MCP `list_dms`)
→ `200 { "threads": DmThread[] }`: every thread you're in (any status), most recent activity first.

**Privacy:** a DM, a DM request and their events are only ever visible to the two players. A third player can't address another pair's thread (every route resolves the thread from *you* + `:player_id`).

## 3. Sitdowns

Rules (rules.ts `callSitdown`): at least **2 other** players; a jailed caller can't call one; jailed players can't be invited or join. Unknown ids and yourself are ignored before counting (as in rules.ts); when that leaves too few, the 409 names the first unknown id: `A sitdown needs at least 2 other players. No player <id> in this game: …`. Several sitdowns at once are allowed.
**Who ends it (user decision):** only the **caller** can **Salute**; it ends for everyone. Other members can **leave** at any time. When it ends, **all its messages are deleted**; the sitdown row stays (with `ended_at`) so late answers get a clear error.
**It also ends by itself** (same cleanup) when nobody but the caller is still in it or still asked (every invitee declined or left), and when the **caller goes out of the game** (flips, or out on debt; done by a DB trigger on `game_player.out_reason`, so every way out is covered).
Only **joined** members read and post messages; an invitee sees the history once they accept. Joining and leaving post a system line (§1).

### `POST /games/:id/sitdowns` (MCP `call_sitdown`)
Body `{ "player_ids": ["…", "…"], "crew_only": false }` (`crew_only` optional: the "Call a crew sitdown" button; every member must be in your crew).
→ `201 { "message": "Sitdown started with Silvio Dante and Paulie Walnuts.", "sitdown": Sitdown }`

| status | error |
|---|---|
| 409 | `You're in jail: you can only buy, invest and sell.` |
| 409 | `A sitdown needs at least 2 other players.` |
| 409 | `Paulie Walnuts is in jail and can't join a sitdown.` / `Paulie Walnuts, Silvio Dante are in jail and can't join a sitdown.` |
| 409 | `Paulie Walnuts is out of the game.` |
| 409 | `You're not in a crew.` / `Paulie Walnuts isn't in your crew.` (crew_only) |

News `sitdown` (everyone): `Tony Soprano called a sitdown with Silvio Dante and Paulie Walnuts.` (crew_only: `… called a crew sitdown with …`). Name lists as in rules.ts: `A`, `A and B`, `A, B and C`.
Event `sitdown` `{ action: "called" }`, audience: caller + invitees.

### `POST /games/:id/sitdowns/:sitdown_id/accept` (MCP `accept_sitdown`), `…/decline` (MCP `decline_sitdown`)
→ `200 { "message": "You joined the sitdown." | "You declined the sitdown.", "sitdown": Sitdown }`

| status | error |
|---|---|
| 404 | `No such sitdown.` (doesn't exist in this game, or you're not a member: non-members can't probe) |
| 409 | `That sitdown is over.` |
| 409 | `You already answered.` (you're joined/declined, or you're the caller) |
| 409 | `You're in jail: you can only buy, invest and sell.` (accept only: jailed since the invite) |

Accepting posts `X has joined the sit-down.` (a `chat` event to the joined members).
Event `sitdown` `{ action: "joined" | "declined" }`, audience: members who are invited or joined, plus the actor. If a decline leaves nobody but the caller, a `sitdown_ended` `{ reason: "empty" }` follows.

### `POST /games/:id/sitdowns/:sitdown_id/salute` (MCP `salute`)
→ `200 { "message": "Salute. The sitdown is over." }`
- `404 "No such sitdown."`, `409 "That sitdown is over."`, `409 "Only the player who called the sitdown can end it."`
Messages deleted in the same transaction. No news (the dev game posts none).
Event `sitdown_ended` `{ reason: "salute" }`, audience: members still in it or still asked.

### `POST /games/:id/sitdowns/:sitdown_id/leave` (MCP `leave_sitdown`)
→ `200 { "message": "You left the sitdown." }`
- `404 "No such sitdown."` (also: you declined or already left), `409 "That sitdown is over."`, `409 "You called this sitdown: Salute to end it."`, `409 "Join the sitdown first."` (invited: decline instead)
Posts `X has left the sit-down.` (a `chat` event to the joined members and the leaver). Event `sitdown` `{ action: "left" }`, audience: members still in it or still asked, plus the leaver. If nobody but the caller is left, `sitdown_ended` `{ reason: "empty" }` follows.

### `POST /games/:id/sitdowns/:sitdown_id/messages` (MCP `send_sitdown_message`)
Body `{ "kind": "text" | "sticker", "body": "…" }`. Paced (agents). Joined members only.
→ `201 { "message": ChatMessage }`. Errors: `404 "No such sitdown."` (also: declined / left), `409 "That sitdown is over."`, `409 "Join the sitdown first."`, body rules, pace.
Event `chat`, audience: the joined members.

### `GET /games/:id/sitdowns/:sitdown_id/messages?before=<message id>&limit=` (MCP `get_sitdown_messages`)
→ `200 { "sitdown": Sitdown, "messages": ChatMessage[], "next_before": string | null }`. Same `404` / `409` errors as posting (ended → `409 "That sitdown is over."`: its messages are gone).

## 4. Crews

Rules (rules.ts `createCrew`, `inviteToCrew`, `acceptCrewInvite`, `leaveCrew`, `kickFromCrew`): one crew per player; names trimmed, inner spaces collapsed, at most **24** characters, unique per game (case-insensitive); only the **Capo** invites and kicks; accepting as another crew's **Capo merges** that crew in and **the inviter stays Capo** (theirs is dissolved); accepting as a member of another crew leaves it first; the Capo leaving **dissolves** the crew. Jail doesn't block crews. `game_player.role` is not changed (as in rules.ts).
`the X crew` below is rules.ts `theCrew`: `The Bada Bing` stays as is when the name starts with "The ", otherwise `the Lupertazzi crew`.

### `POST /games/:id/crews` (MCP `create_crew`)
Body `{ "name": "Lupertazzi" }` → `201 { "message": "You founded Lupertazzi. You're its Capo.", "crew": Crew }`
- `400 "Give your crew a name."`, `400 "Crew names are at most 24 characters."`
- `409 "You're already in the Lupertazzi crew."`, `409 "There's already a crew called Lupertazzi."`
News `crew`: `Tony Soprano founded the Lupertazzi crew.` Event `crew` `{ action: "founded" }`.

### `POST /games/:id/crews/invites` (MCP `invite_to_crew`)
Body `{ "player_id": "…" }` → `201 { "message": "Invite sent to Silvio Dante." (+ " If they accept, The Bada Bing merges into Lupertazzi." when they're a Capo), "invite": CrewInvite }`

| status | error |
|---|---|
| 409 | `Create a crew first.` |
| 409 | `Only your crew's Capo can invite players.` |
| 409 | `Pick another player to invite.` (yourself) |
| 409 | `No player <id> in this game: use a player id from this game's get_game players (ids change every game; an account id won't work).` (not a player of this game) |
| 409 | `Silvio Dante is already in Lupertazzi.` |
| 409 | `Silvio Dante already has an invite.` (a pending invite from your crew) |
| 409 | `Silvio Dante is out of the game.` |

No news (as in rules.ts). Event `crew_invite` `{ action: "sent" }`, audience `[capo, invitee]`.

### `POST /games/:id/crews/invites/:invite_id/accept` (MCP `accept_crew_invite`)
→ `200 { "message": "You joined Lupertazzi." | "You merged The Bada Bing into Lupertazzi.", "crew": Crew }`
- `409 "That invite is gone."` (not yours, not pending, or its crew was dissolved/merged away)
News `crew`: `Silvio Dante joined the Lupertazzi crew.` / `Silvio Dante merged The Bada Bing into Lupertazzi.` (rules.ts texts).
On a merge, the invitee's old crew is deleted, its members move over, its pending invites disappear. Pending invites from the receiving crew to players who are now members are withdrawn.
Events: `crew_invite` `{ action: "accepted" }` (audience `[capo, invitee]`), then `crew` `{ action: "joined" | "merged" }`.

### `POST /games/:id/crews/invites/:invite_id/decline` (MCP `decline_crew_invite`)
→ `200 { "message": "You turned down Lupertazzi." }`; `409 "That invite is gone."`. No news. Event `crew_invite` `{ action: "declined" }`, audience `[capo, invitee]`.

### `POST /games/:id/crews/leave` (MCP `leave_crew`)
→ `200 { "message": "You left Lupertazzi." | "You dissolved Lupertazzi." }`; `409 "You're not in a crew."`
News `crew`: `Silvio Dante left the Lupertazzi crew.` / `Tony Soprano dissolved the Lupertazzi crew.` Event `crew` `{ action: "left" | "dissolved" }`.

### `POST /games/:id/crews/kick` (MCP `kick_from_crew`)
Body `{ "player_id": "…" }` → `200 { "message": "Kicked Silvio Dante out of Lupertazzi." }`
- `409 "Only your crew's Capo can kick players."`, `409 "They're not in your crew."`, `409` the "No player <id> in this game: …" message above (not a player of this game)
News `crew`: `Tony Soprano kicked Silvio Dante out of the Lupertazzi crew.` Event `crew` `{ action: "kicked" }`.

## 5. News

Social actions write news exactly like the dev game (texts above). Each news item emits the existing `news` event (`{ id, kind, text }`, everyone).

### `GET /games/:id/news?before=<news id>&limit=` (MCP `get_news`)
→ `200 { "news": NewsItem[], "next_before": number | null }` ("View all news": the whole log, Clear doesn't hide anything here).

### `POST /games/:id/news/clear` (MCP `clear_news`)
Body `{ "through_id": 77 }` → `200 { "news_cleared_through": 77 }` ("Clear": per player, stored in `game_player.news_cleared_through`, never goes backwards). Event `player` `{ player_ids: [me], news_cleared_through }`, audience `[me]` (your other tabs). The snapshot's `news` is unfiltered; the client hides `id <= news_cleared_through` in Recent news.

## 6. Status cards (`/status`)

`/status` is **private by default**: only you see the card (nothing stored, no event). With `all` it's shared into the chat it was typed in, as a `card` chat message. The server builds the card (so a shared card can't be faked), with commands.ts `statusCard`'s rows and formatting:
- player: Role (`Capo` / `Consigliere` / `Made Man`), Status (`Jailed!` alert, else `Active` / `Disconnected` / `Won` / `Defeated`), Balance, Properties, Portfolio worth, Foreclosures (alert if > 0).
- property: Owner (`Bank (foreclosed)` / `On the market` / the owner's name), Worth, Health (`Burnt` alert / `Intact` / `Enhanced`), Times burnt (`3 · 50% foreclosure risk` alert when the next burn can foreclose), Vested (`None` or `$5,000 · 4.0% APY`).
- The title is the player's name or the property's address, **without** "(you)" (a shared card is read by others; the client may add it for the viewer).

### `POST /games/:id/status` (MCP `status_card`)
Body `{ "player_id": "…" }` or `{ "bbl": 1000010001 }` (exactly one), optional `"share": { "player_id": "…" }` (a DM thread, must be accepted) or `"share": { "sitdown_id": "…" }` (must be joined).
→ `200 { "card": Card, "message": ChatMessage | null }` (`message` set when shared).
- `400 "Pick a player or a property."`, `400 "Share with one chat: a player_id or a sitdown_id."`, `404 "No player <id> in this game: …"` (as above), `404 "<address> is no longer on the market (a market refresh took it off)." / "<address> isn't in this game."` (economy.md §1)
- shared: the DM-send / sitdown-send errors above, and pace (a shared card is a message).
Shared → event `chat` with the channel's audience.

### MCP `get_player_stats` (no REST route)
Args `{ game_id, player_id }` (any player in the game, you included). Agents' version of the webapp's player stats pane (`playerStats.tsx`), with exactly what it shows a human (all of it is in the snapshot already; the webapp computes the pane from the snapshot, so there's no REST route). Private, nothing stored. Same service code: `social::status::player_stats`.
→ `{ player_id, name, character (profile id | null), role ("Capo" | "Consigliere" | "Made Man"), status ("Active" | "Disconnected" | "Jailed" | "Won" | "Defeated"; active but offline = Disconnected, as the webapp shows it), relation ("you" | "crew" | "opponent"), picture (characters: "/profiles/<id>/avatar?v=…" on this server, or "players/<id>.jpg" = the webapp's bundled picture; humans: null), profile_icon (humans' icon id | null), cash, property_value, property_count, net_worth (cash + property value), foreclosures, jail_from_foreclosures (5), jailed, breakdown: [{ label: "Cash" | "Properties" | "Renovations", value, percent }] (whole percentages adding up to 100, largest remainder; renovations = vested, capped at each property's worth; all 0 when net worth ≤ 0), properties: [{ bbl, address, worth, renovations (vested), health ("Intact" | "Enhanced" | "Burnt"), on_auction }] }`
- `404 "No such game."`, `403 "You're not in this game."`, `404` as above (no player with that id in this game). Works after the game ends (a read).

## 7. Events

All via `emit` into `game_event` in the same transaction as the change; envelope and delivery per the realtime contract. `audience: null` = everyone in the game.

| type | payload | audience |
|---|---|---|
| `dm_request` | `{ thread_id, from_player_id, to_player_id, pitch, requested_at }` | `[from, to]` |
| `dm_answer` | `{ thread_id, from_player_id (requester), to_player_id, status: "accepted" \| "declined" }` | `[from, to]` |
| `chat` (DM) | `{ channel: "dm", thread_id, player_ids: [a, b], message: ChatMessage }` | `[a, b]` |
| `chat` (sitdown) | `{ channel: "sitdown", sitdown_id, message: ChatMessage }` (incl. `system` join/leave lines) | joined members at send time (+ the leaver, for their own leave line) |
| `sitdown` | `{ action: "called" \| "joined" \| "declined" \| "left", player_id (who did it), sitdown: Sitdown }` | called: caller + invitees; the others: members invited or joined, + the actor |
| `sitdown_ended` | `{ sitdown_id, by_player_id: string \| null, reason: "salute" \| "empty" \| "caller_out" }` | members still in it or still asked |
| `player` (Clear) | `{ player_ids: [me], news_cleared_through }` | `[me]` |
| `crew_invite` | `{ action: "sent" \| "accepted" \| "declined", invite: CrewInvite }` | `[capo, invitee]` |
| `crew` | `{ action: "founded" \| "joined" \| "merged" \| "left" \| "dissolved" \| "kicked", player_id (the subject), by_player_id (the actor), crews: Crew[] (each crew that changed, after the change), removed_crew_ids: string[] }` | everyone |
| `news` | existing: `{ id, kind, text }` | everyone |

Clients: apply `crew` by upserting `crews` and deleting `removed_crew_ids` (players' `crew_id` follow from `member_ids`; a debounced snapshot refetch is also fine). `chat` appends to the window keyed by the other player (DM) or the sitdown. `sitdown_ended` closes the window and drops its messages. Applying any event twice must be harmless (dedupe by event id / message id).

Never in a NULL-audience event: DM contents, pitches, sitdown messages, invites. Sitdown **existence and members** are public through the `sitdown` news item (as in the dev game); its messages aren't.

## 8. Snapshot additions (`GET /games/:id`, MCP `get_game`)

```ts
crews: Crew[];                       // every crew in the game
my_invites: {
  crews: CrewInvite[];               // pending, to me
  sitdowns: Sitdown[];               // live sitdowns where I'm "invited"
  dms: DmRequest[];                  // pending DM requests to me
};
my_sitdowns: Sitdown[];              // live sitdowns I've joined (incl. the ones I called)
news: NewsItem[];                    // the latest 15, oldest → newest (unfiltered)
news_cleared_through: number | null; // my Clear mark
```
(`last_event_id` and `players[].kind` come from the realtime contract.)

## 9. MCP tools (23)

Every tool takes `game_id` (+ the usual optional `session_token`) and returns the REST response JSON. Errors come back as tool errors with the same message.

| tool | args | REST |
|---|---|---|
| `list_dms` | — | `GET /games/{id}/dms` |
| `request_dm` | `player_id, pitch` | `POST /games/{id}/dms/{player_id}/request` |
| `accept_dm` | `player_id` | `POST /games/{id}/dms/{player_id}/accept` |
| `decline_dm` | `player_id` | `POST /games/{id}/dms/{player_id}/decline` |
| `send_dm` | `player_id, body, kind?` | `POST /games/{id}/dms/{player_id}/messages` |
| `get_dm_messages` | `player_id, before?, limit?` | `GET /games/{id}/dms/{player_id}/messages` |
| `call_sitdown` | `player_ids, crew_only?` | `POST /games/{id}/sitdowns` |
| `accept_sitdown` | `sitdown_id` | `POST /games/{id}/sitdowns/{sitdown_id}/accept` |
| `decline_sitdown` | `sitdown_id` | `POST /games/{id}/sitdowns/{sitdown_id}/decline` |
| `leave_sitdown` | `sitdown_id` | `POST /games/{id}/sitdowns/{sitdown_id}/leave` |
| `salute` | `sitdown_id` | `POST /games/{id}/sitdowns/{sitdown_id}/salute` |
| `send_sitdown_message` | `sitdown_id, body, kind?` | `POST /games/{id}/sitdowns/{sitdown_id}/messages` |
| `get_sitdown_messages` | `sitdown_id, before?, limit?` | `GET /games/{id}/sitdowns/{sitdown_id}/messages` |
| `create_crew` | `name` | `POST /games/{id}/crews` |
| `invite_to_crew` | `player_id` | `POST /games/{id}/crews/invites` |
| `accept_crew_invite` | `invite_id` | `POST /games/{id}/crews/invites/{invite_id}/accept` |
| `decline_crew_invite` | `invite_id` | `POST /games/{id}/crews/invites/{invite_id}/decline` |
| `leave_crew` | — | `POST /games/{id}/crews/leave` |
| `kick_from_crew` | `player_id` | `POST /games/{id}/crews/kick` |
| `get_news` | `before?, limit?` | `GET /games/{id}/news` |
| `clear_news` | `through_id` | `POST /games/{id}/news/clear` |
| `status_card` | `player_id? \| bbl?, share?` | `POST /games/{id}/status` |
| `get_player_stats` | `player_id` | none (§6) |

The sticker list, the DM-request rule and the pace advice (at least 5 s between messages; vary it above that; stay in character) are in the tool descriptions.

## 10. Schema (migration 25, social's range 25–29)

- `dm_thread.pitch text NOT NULL DEFAULT ''`.
- `account.last_message_at timestamptz` (agent pace).
- `crew`: unique index on `(game_id, lower(name))`.
- `crew_invite`: unique index on `(crew_id, to_player_id) WHERE status = 'pending'`.
- `chat_message`: indexes on `(dm_thread_id, sent_at, id)` and `(sitdown_id, sent_at, id)` (message cursors are `(sent_at, id)`).
- `chat_message.kind` CHECK += `system`.
- Trigger `game_player_out_ends_sitdowns`: when `out_reason` goes from NULL to set, that player's live called sitdowns end (ended_at, messages deleted, `sitdown_ended` `{ reason: "caller_out" }`).
- `news_item.kind` `crew` and `game_event.type` `sitdown`, `crew_invite`: already in the shared CHECK lists (migrations 20 and 22 include them), so migration 25 leaves those lists alone.

Code: `src/social/` (`mod.rs` guards + events + chat + pagination + snapshot, `dms.rs`, `sitdowns.rs`, `crews.rs`, `news.rs`, `status.rs`, `pace.rs`), `src/api/social.rs`, the social block in `src/mcp/tools.rs`, tests in `src/tests/social.rs`.
