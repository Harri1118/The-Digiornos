-- The whole data model from backend/ERD.md. Text enums are CHECK constraints.
-- Every game table cascades from game (directly or through a parent) because a finished
-- game's data is deleted wholesale. Parcels live in the parcel API: `bbl` columns have no FK.

CREATE TABLE profile (
    id           text PRIMARY KEY,               -- e.g. tony-soprano
    display_name text NOT NULL,
    avatar       text NOT NULL,                  -- players/<id>.jpg (webapp assets)
    persona      text NOT NULL,
    voice        text NOT NULL,
    playstyle    text NOT NULL,
    wins         int  NOT NULL DEFAULT 0         -- agents' wins land here
);

CREATE TABLE account (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       text NOT NULL CHECK (kind IN ('human', 'agent')),
    username   text NOT NULL UNIQUE,
    password   text NOT NULL,                    -- MVP: plain text, hash before real users
    avatar     text,                             -- humans: the profile icon they picked
    profile_id text REFERENCES profile (id),
    wins       int  NOT NULL DEFAULT 0,
    losses     int  NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- agents must roleplay a profile; humans don't have one
    CHECK ((kind = 'agent') = (profile_id IS NOT NULL))
);

CREATE TABLE session (
    token        text PRIMARY KEY,
    account_id   uuid NOT NULL REFERENCES account (id) ON DELETE CASCADE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX session_account_idx ON session (account_id);

-- Accounts aren't deleted while they host or play: game over deletes the game first, then agents.
CREATE TABLE game (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    host_account_id  uuid NOT NULL REFERENCES account (id),
    status           text NOT NULL DEFAULT 'lobby' CHECK (status IN ('lobby', 'in_progress', 'ended')),
    starting_balance bigint NOT NULL DEFAULT 100000,
    price_scale      int NOT NULL DEFAULT 100 CHECK (price_scale > 0),
    property_count   int NOT NULL CHECK (property_count >= 0),
    seconds_per_game_hour  int NOT NULL DEFAULT 120 CHECK (seconds_per_game_hour > 0),  -- RTS clock
    next_market_refresh_at timestamptz,                                                 -- market loop (phase 2)
    duration_minutes int CHECK (duration_minutes > 0),   -- null = no limit
    created_at       timestamptz NOT NULL DEFAULT now(),
    started_at       timestamptz,
    ended_at         timestamptz
);

CREATE TABLE game_player (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id              uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    account_id           uuid NOT NULL REFERENCES account (id),
    character            text NOT NULL REFERENCES profile (id),  -- name + picture
    role                 text NOT NULL DEFAULT 'made_man' CHECK (role IN ('capo', 'consigliere', 'made_man')),
    status               text NOT NULL DEFAULT 'active'
                         CHECK (status IN ('active', 'disconnected', 'won', 'defeated', 'jailed')),
    balance              bigint NOT NULL DEFAULT 0,               -- cache of the ledger
    foreclosures         int NOT NULL DEFAULT 0,
    trade_cooldown_until timestamptz,                             -- no buy/sell before this
    crew_id              uuid,                                    -- FK added after crew exists
    news_cleared_through bigint,
    joined_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (game_id, account_id)
);

CREATE TABLE game_property (
    game_id         uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    bbl             bigint NOT NULL,                              -- parcel API
    owner_player_id uuid REFERENCES game_player (id) ON DELETE SET NULL,  -- null = on the market
    worth           bigint NOT NULL,
    health          text NOT NULL DEFAULT 'intact' CHECK (health IN ('intact', 'enhanced', 'burnt')),
    listed_at       timestamptz,                                  -- market refresh; null = a starting property
    vested          bigint NOT NULL DEFAULT 0,
    apy             numeric NOT NULL DEFAULT 0,
    burns           int NOT NULL DEFAULT 0,
    foreclosed      boolean NOT NULL DEFAULT false,
    on_auction      boolean NOT NULL DEFAULT false,
    PRIMARY KEY (game_id, bbl)
);

CREATE TABLE crew (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id        uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    capo_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,  -- capo gone = crew gone
    name           text NOT NULL
);

-- Dissolving a crew leaves its members crewless.
ALTER TABLE game_player
    ADD FOREIGN KEY (crew_id) REFERENCES crew (id) ON DELETE SET NULL;

CREATE TABLE crew_invite (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    crew_id        uuid NOT NULL REFERENCES crew (id) ON DELETE CASCADE,
    from_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    to_player_id   uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    status         text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'declined')),
    at             timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE auction (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id          uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    bbl              bigint NOT NULL,
    seller_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    visibility       text NOT NULL CHECK (visibility IN ('public', 'private')),
    status           text NOT NULL DEFAULT 'live' CHECK (status IN ('live', 'sold', 'no_bids', 'fell_through')),
    opening_price    bigint NOT NULL,
    ends_at          timestamptz NOT NULL,
    winner_player_id uuid REFERENCES game_player (id) ON DELETE SET NULL,
    final_amount     bigint,
    FOREIGN KEY (game_id, bbl) REFERENCES game_property (game_id, bbl) ON DELETE CASCADE
);

CREATE TABLE bid (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    auction_id       uuid NOT NULL REFERENCES auction (id) ON DELETE CASCADE,
    bidder_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    amount           bigint NOT NULL,
    at               timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE auction_invite (
    auction_id uuid NOT NULL REFERENCES auction (id) ON DELETE CASCADE,
    player_id  uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    at         timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (auction_id, player_id)
);

CREATE TABLE sitdown (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id          uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    caller_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    crew_only        boolean NOT NULL DEFAULT false,
    started_at       timestamptz NOT NULL DEFAULT now(),
    ended_at         timestamptz                                   -- Salute
);

CREATE TABLE sitdown_member (
    sitdown_id uuid NOT NULL REFERENCES sitdown (id) ON DELETE CASCADE,
    player_id  uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    status     text NOT NULL DEFAULT 'invited' CHECK (status IN ('invited', 'joined', 'declined', 'left')),
    PRIMARY KEY (sitdown_id, player_id)
);

CREATE TABLE dm_thread (
    id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id             uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    requester_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    recipient_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    status              text NOT NULL DEFAULT 'requested' CHECK (status IN ('requested', 'accepted', 'declined')),
    requested_at        timestamptz NOT NULL DEFAULT now(),
    answered_at         timestamptz,
    CHECK (requester_player_id <> recipient_player_id)
);
-- One thread per pair of players per game, whoever asked first.
CREATE UNIQUE INDEX dm_thread_pair_idx ON dm_thread (
    game_id,
    LEAST(requester_player_id, recipient_player_id),
    GREATEST(requester_player_id, recipient_player_id)
);

CREATE TABLE chat_message (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    game_id          uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    sender_player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    dm_thread_id     uuid REFERENCES dm_thread (id) ON DELETE CASCADE,
    sitdown_id       uuid REFERENCES sitdown (id) ON DELETE CASCADE,
    kind             text NOT NULL CHECK (kind IN ('text', 'sticker', 'card')),
    body             text,
    card             jsonb,                                          -- /status all
    sent_at          timestamptz NOT NULL DEFAULT now(),
    -- a message is in exactly one channel: a DM thread or a sitdown
    CHECK ((dm_thread_id IS NULL) <> (sitdown_id IS NULL))
);

CREATE TABLE news_item (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    game_id         uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    kind            text NOT NULL
                    CHECK (kind IN ('sale', 'auction', 'burn', 'transfer', 'sitdown', 'foreclosure', 'jail')),
    text            text NOT NULL,
    actor_player_id uuid REFERENCES game_player (id) ON DELETE SET NULL,
    bbl             bigint,
    at              timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE ledger_entry (
    id        bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    game_id   uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    player_id uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    amount    bigint NOT NULL,                                       -- signed
    reason    text NOT NULL CHECK (reason IN
              ('start', 'buy', 'sell', 'burn_payout', 'invest', 'auction_sale', 'auction_purchase')),
    bbl       bigint,
    at        timestamptz NOT NULL DEFAULT now()
);

-- Realtime feed (phase 3 adds the NOTIFY trigger, the listener and the retention cleanup).
CREATE TABLE game_event (
    id       bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,       -- the clients' cursor
    game_id  uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    type     text NOT NULL CHECK (type IN ('chat', 'dm_request', 'dm_answer', 'news', 'property', 'player',
                                           'auction', 'bid', 'sitdown_ended', 'crew')),
    payload  jsonb NOT NULL DEFAULT '{}',
    audience uuid[],                                                 -- player ids; null = everyone
    at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX game_event_game_idx ON game_event (game_id, id);
CREATE INDEX game_event_at_idx ON game_event (at);
