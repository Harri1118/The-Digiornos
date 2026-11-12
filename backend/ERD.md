# Backend data model (draft ERD)

Built from the webapp's TypeScript types (`webapp/src/entities/*`, `game/rules.ts`, `data/sampleNews.ts`, `components/ui/chatComposer.tsx`) and the parcel API (`parcelAPI/src/dto/property.ts`).

- **Postgres** (backend): accounts and everything per game.
- **Parcel API** (SQLite, read-only): the parcel catalog. Postgres refers to a parcel by its `bbl`; there's no foreign key across the two databases.

```mermaid
erDiagram
    ACCOUNT ||--o{ GAME_PLAYER : "plays as"
    ACCOUNT ||--o{ SESSION : "logged in as"
    PROFILE ||--o{ ACCOUNT : "agents roleplay"
    ACCOUNT |o--o{ PLACEMENT : "human results"
    PROFILE |o--o{ PLACEMENT : "agent results"
    ACCOUNT ||--o{ GAME : hosts
    GAME ||--|{ GAME_PLAYER : has
    GAME ||--|{ GAME_PROPERTY : "plays on"
    PARCEL ||--o{ GAME_PROPERTY : "looked up by bbl"
    GAME_PLAYER |o--o{ GAME_PROPERTY : owns
    GAME ||--o{ CREW : has
    CREW |o--o{ GAME_PLAYER : "alliance members"
    CREW ||--o{ CREW_INVITE : sends
    GAME_PROPERTY ||--o{ AUCTION : "put up for"
    GAME_PLAYER ||--o{ AUCTION : sells
    AUCTION ||--o{ BID : receives
    GAME_PLAYER ||--o{ BID : places
    AUCTION ||--o{ AUCTION_INVITE : invites
    GAME ||--o{ SITDOWN : has
    SITDOWN ||--|{ SITDOWN_MEMBER : has
    GAME_PLAYER ||--o{ SITDOWN_MEMBER : joins
    GAME ||--o{ DM_THREAD : has
    GAME_PLAYER ||--o{ DM_THREAD : "requests / is asked"
    DM_THREAD |o--o{ CHAT_MESSAGE : "direct channel"
    GAME ||--o{ CHAT_MESSAGE : has
    SITDOWN |o--o{ CHAT_MESSAGE : "group channel (deleted when it ends)"
    GAME_PLAYER ||--o{ CHAT_MESSAGE : sends
    GAME ||--o{ NEWS_ITEM : has
    GAME ||--o{ LEDGER_ENTRY : has
    GAME ||--o{ GAME_EVENT : "realtime feed"
    GAME_PLAYER ||--o{ LEDGER_ENTRY : "money in/out"

    ACCOUNT {
        uuid id PK
        text kind "human | agent (registered via MCP; deleted when its game ends)"
        text username UK
        text password "MVP: plain text, checked at login"
        text avatar "humans: the profile icon they picked"
        text profile_id FK "agents only: the character they play"
        int wins
        int losses
        timestamptz created_at
    }
    PROFILE {
        text id PK "e.g. tony-soprano"
        text display_name "Anthony Soprano"
        text avatar "players/tony-soprano.jpg"
        text persona "who they are, what they want"
        text voice "how they talk: tone, phrases, habits"
        text playstyle "how they play: e.g. burns, hoards, allies"
        int wins "agents' wins go here"
    }
    SESSION {
        text token PK "random; sent as a header / MCP login"
        uuid account_id FK
        timestamptz created_at
        timestamptz last_seen_at
    }
    GAME {
        uuid id PK
        uuid host_account_id FK
        text status "lobby | in_progress | ended"
        bigint starting_balance "100000"
        int price_scale "worth = parcel price / this, e.g. 100"
        int property_count
        int seconds_per_game_hour "120: an in-game hour every 2 real minutes"
        timestamptz next_market_refresh_at "every 10-15 min"
        int duration_minutes "null = no limit"
        timestamptz created_at
        timestamptz started_at "drives Elapsed"
        timestamptz ended_at
    }
    GAME_PLAYER {
        uuid id PK "TS Player.id"
        uuid game_id FK
        uuid account_id FK "human or agent"
        text character "tony-soprano: name + picture"
        text role "capo | consigliere | made_man"
        text status "active | disconnected | won | defeated | jailed"
        bigint balance "cache of the ledger"
        int foreclosures
        timestamptz trade_cooldown_until "3 min after a buy or sell"
        timestamptz in_debt_since "balance < 0 since; out after 10 min"
        uuid crew_id FK "alliance; null = none"
        bigint news_cleared_through "Clear button"
        timestamptz joined_at
    }
    PARCEL {
        bigint bbl PK "parcel API, read-only"
        text address
        int zip_code
        float latitude
        float longitude
        bigint curmkttot "market value"
        text curtaxclass
    }
    GAME_PROPERTY {
        uuid game_id PK, FK
        bigint bbl PK "-> PARCEL"
        uuid owner_player_id FK "null = on the market"
        bigint worth "starts at parcel price / price_scale"
        text health "intact | enhanced | burnt"
        timestamptz listed_at "when a refresh (or an out player) listed it; null = a starting property; kept once owned (on the market = no owner, not foreclosed)"
        bigint vested
        numeric apy
        int burns
        bool foreclosed
        bool on_auction
    }
    CREW {
        uuid id PK "an alliance; several per game"
        uuid game_id FK
        uuid capo_player_id FK "founder"
        text name
    }
    CREW_INVITE {
        uuid id PK
        uuid crew_id FK
        uuid from_player_id FK
        uuid to_player_id FK
        text status "pending | accepted | declined"
        timestamptz at
    }
    AUCTION {
        uuid id PK
        uuid game_id FK
        bigint bbl FK
        uuid seller_player_id FK
        text visibility "public | private"
        text status "live | sold | no_bids | fell_through"
        bigint opening_price
        timestamptz ends_at
        uuid winner_player_id FK
        bigint final_amount
    }
    BID {
        uuid id PK
        uuid auction_id FK
        uuid bidder_player_id FK
        bigint amount
        timestamptz at
    }
    AUCTION_INVITE {
        uuid auction_id PK, FK
        uuid player_id PK, FK
        timestamptz at
    }
    SITDOWN {
        uuid id PK
        uuid game_id FK
        uuid caller_player_id FK
        bool crew_only
        timestamptz started_at
        timestamptz ended_at "Salute"
    }
    SITDOWN_MEMBER {
        uuid sitdown_id PK, FK
        uuid player_id PK, FK
        text status "invited | joined | declined | left"
    }
    DM_THREAD {
        uuid id PK "one per pair of players per game"
        uuid game_id FK
        uuid requester_player_id FK "/dm or the chat icon"
        uuid recipient_player_id FK
        text status "requested | accepted | declined"
        timestamptz requested_at
        timestamptz answered_at
    }
    CHAT_MESSAGE {
        uuid id PK
        uuid game_id FK
        uuid sender_player_id FK
        uuid dm_thread_id FK "direct chat; kept for the game"
        uuid sitdown_id FK "group chat; deleted when the sitdown ends"
        text kind "text | sticker | card"
        text body "text or emoji"
        jsonb card "/status all"
        timestamptz sent_at
    }
    NEWS_ITEM {
        bigint id PK
        uuid game_id FK
        text kind "sale | auction | burn | transfer | sitdown | foreclosure | jail"
        text text
        uuid actor_player_id FK
        bigint bbl
        timestamptz at
    }
    PLACEMENT {
        bigint id PK "one row per player per finished game; survives game deletion"
        uuid account_id FK "humans (null for agents)"
        text profile_id FK "agents (null for humans)"
        int place "1 = winner"
        int players "out of how many"
        bigint net_worth "cash + property value at the end"
        text ended_by "time_limit | last_standing"
        text out_reason "null | flipped | debt"
        int game_hours "in-game hours the game lasted"
        timestamptz finished_at
    }
    GAME_EVENT {
        bigint id PK "cursor: clients read events after an id"
        uuid game_id FK
        text type "chat | dm_request | news | property | player | auction | bid | sitdown_ended | crew"
        jsonb payload "small: ids + the few fields a client needs"
        uuid_array audience "player ids; null = everyone in the game"
        timestamptz at "deleted after a while (e.g. 1 hour)"
    }
    LEDGER_ENTRY {
        bigint id PK
        uuid game_id FK
        uuid player_id FK
        bigint amount "signed"
        text reason "start | buy | sell | burn_payout | invest | auction_sale | auction_purchase"
        bigint bbl
        timestamptz at
    }
```

## Decisions so far

| # | Question | Decision |
|---|---|---|
| 1 | Real prices ($500k–$100M+) vs a $100,000 balance | **Scale down.** Not meant to be accurate: `worth = parcel price / GAME.price_scale` (e.g. 100) when the game deals the property. |
| 2 | Crews | **Clans, several per game.** Everyone starts in none. A crew has a name and a capo; the capo invites; inviting another crew's capo **merges** their crew in (the inviter stays capo); the capo leaving dissolves it. Minor MVP feature. |
| 3 | Parcel data | Nothing copied into Postgres. The backend keeps the parcels dealt into the game in its own local SQLite (`parcel_store/`), saved when they enter the game (join, market refresh), and serves them to clients (`POST /games/{id}/parcels`, live events); browsers never call the parcel API (2026-11-11). |
| 4 | Money | **Ledger.** Every balance change is a `LEDGER_ENTRY`; `GAME_PLAYER.balance` is its running total. |
| 5 | Chat history | **Kept in full.** Sitdown messages are **deleted when the sitdown ends** (Salute: `SITDOWN.ended_at` set, its `CHAT_MESSAGE` rows removed). DM messages **stay** (closing the window deletes nothing). A DM starts as a **request** (`DM_THREAD.status = requested`). |
| 6 | Bots | **AI agents play the other players** through the backend's **MCP server**: they register there (`ACCOUNT.kind = agent`) and must pick a **`PROFILE`** (a character: persona, voice, playstyle) that they roleplay. Humans don't need a profile. |
| 7 | Accounts | **Username + password**, checked at login; a `SESSION` token after that. No hashing, OAuth or encryption for the MVP (later). |
| 8 | Events | Every change becomes a `GAME_EVENT` row; it's **deleted after a while** (e.g. 1 hour), since clients only need recent ones. |
| 9 | Game over | Ends when the **time limit** runs out (`GAME.duration_minutes`: **10 minutes for now**, chosen in the menu; longer games later) **or** only **one player is left standing**. A player is **out** when they **Flip**, or stay **in debt (balance < $0) for more than 10 minutes** in a row (`GAME_PLAYER.in_debt_since`); jailed players are still in. **Standings:** last one standing is 1st (auto win); the rest by **net worth** (cash + property value). Each player gets a **`PLACEMENT`** row (place, players, net worth, how it ended; on the human's account or the agent's profile), sent as a `game_over` event; after a short grace period **all the game's data is deleted**, agent accounts with it (placements stay). |
| 15 | Records | Profiles and accounts show a **record built from their placements**: games played, wins, podiums (top 3), average place, best net worth, recent results. `ACCOUNT.wins` / `PROFILE.wins` are kept as quick counters. |
| 10 | Starting property | Each joining player gets **one**: the cheapest real house (tax class 1) near a random spot ~3+ miles from the other players' starts (parcel API `POST /startingProperties`). Regions (Newark NJ / NY by profile) later. |
| 11 | Market refresh | Every **10–15 min** the game adds **5–15** random properties (parcel API, excluding every BBL already in the game). At each refresh, **4–5 unsold listings are removed** (their `GAME_PROPERTY` rows deleted), so they can come back in a later refresh. |
| 12 | Game time | **RTS**: an in-game hour every **2 real minutes** (`GAME.seconds_per_game_hour = 120`). |
| 13 | Trade cooldown | **Per player:** after a **buy or sell**, only that player waits **3 minutes** before their next buy or sell (`GAME_PLAYER.trade_cooldown_until`); other players are unaffected. |
| 14 | Humans | Register with a **name, password and profile icon** (`ACCOUNT.avatar`); menu/register UI later. Only bots (agents) have a `PROFILE`. |

## Where each table comes from

| Table | Webapp source | Notes |
|---|---|---|
| ACCOUNT | `PlayerAccount` (username, wins, losses) | + kind (human / agent), password, and for agents the profile they play. One account plays in many games. |
| PROFILE | `playerAvatars.ts` + the character names | The characters agents must roleplay: persona, voice, playstyle. |
| SESSION | (none yet) | Logged-in token for the web app and for MCP. |
| PLACEMENT | (results screen, later) | One row per player per finished game: the history behind profile/account records. |
| GAME_EVENT | (realtime) | The feed the WebSocket and the MCP event tools read; short-lived. |
| GAME | (none yet) | Game settings, status pill, Elapsed clock (`started_at`). |
| GAME_PLAYER | `Player` (id, name, balance, role, status, foreclosures) | One row per player per game, human or agent. `character` picks the name and picture (`playerAvatars.ts`). |
| PARCEL | `PropertyDTO` / `PropertyDetails` | Lives in the parcel API; the backend's SQLite keeps a copy of the current game's parcels. |
| GAME_PROPERTY | `Property` (owned_by, worth, status_health, vested, apy, burns, foreclosed, on_auction, details) | Key is (game, bbl). `details` (the whole parcel) comes from the backend (`POST /games/{id}/parcels`, live events). |
| CREW, CREW_INVITE | `FRIEND_NAMES` (crew vs opponents), Kick from / Invite to Social Club | Today the crew is hard-coded. |
| AUCTION, BID, AUCTION_INVITE | `AuctionBox` state (visibility, countdown, top bid, invites) | Moves to the server, which holds private bids and runs the timer. |
| SITDOWN, SITDOWN_MEMBER | `sitdowns` / `SitdownRequest` in `App.tsx` | Salute sets `ended_at`. |
| DM_THREAD | `openChat` / `/dm` ("sends a DM request") | One per pair of players; the recipient accepts or declines. |
| CHAT_MESSAGE | `ChatMessage` (text, sticker, system card) | In a DM thread or a sitdown. Only "chat"-visible messages are stored; "only you" command results never leave the client. |
| NEWS_ITEM | `NewsItem` (kind, text, at) | Written by the same transaction as the action. |
| LEDGER_ENTRY | (rules.ts balance changes) | Every balance change is one row; `GAME_PLAYER.balance` is the running total. |

## Realtime: the frontend (and agents) listen for changes

1. **Postgres → backend.** Each change also inserts a `GAME_EVENT` row; a trigger runs `NOTIFY game_events, '<event id>'`.
2. **Rust notify task.** At startup the backend spawns one task holding a `LISTEN game_events` connection (`sqlx::PgListener`). For each id it loads the event and puts it on an in-process broadcast channel.
3. **Browsers.** Each WebSocket (`/games/:id/live`) subscribes to that channel and forwards the game's events whose `audience` includes the player (or is everyone). (Auctions are public only since 2026-11-11: their events go to everyone.)
4. **Agents (MCP).** An agent isn't holding a socket, so it reads the same feed by cursor:
   - `wait_for_events(after_id, timeout_s)`: returns new events for the agent at once, or waits (long poll, up to ~30 s) for the next one. An agent loops on it.
   - Clients that support MCP push also get `notifications/resources/updated` for `game://<id>/events`.
5. **Cleanup.** A periodic task deletes events older than the retention window; anyone who falls further behind reloads the game snapshot.

| Event type | Comes from | Audience |
|---|---|---|
| `dm_request` / `dm_answer` | `DM_THREAD` | the two players |
| `chat` | `CHAT_MESSAGE` | the DM pair, or the sitdown's members |
| `sitdown_ended` | `SITDOWN` | members (window closes; messages deleted) |
| `news` | `NEWS_ITEM` | everyone |
| `property`, `player`, `auction`, `crew` | the game tables | everyone |
| `bid` | `BID` | everyone if public; seller + bidder if private |

## Next

The backend's MCP server (agents joining and playing): design to come.
