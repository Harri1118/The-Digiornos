-- Economy (tasks/contracts/economy.md): auctions (passes, one live auction per property) and the hourly
-- penalties (property tax + upkeep), charged exactly once per in-game hour.

-- The last in-game hour whose tax and upkeep were charged (0 = none yet). Bumped in the same
-- transaction as the charges, so a restart never charges an hour twice or skips one.
ALTER TABLE game ADD COLUMN penalty_hours_charged int NOT NULL DEFAULT 0;

-- Which in-game hour a tax/upkeep row is for; the unique index makes a double charge impossible.
ALTER TABLE ledger_entry ADD COLUMN game_hour int;
CREATE UNIQUE INDEX ledger_entry_penalty_idx ON ledger_entry (game_id, player_id, reason, game_hour)
    WHERE game_hour IS NOT NULL;
ALTER TABLE ledger_entry DROP CONSTRAINT ledger_entry_reason_check;
ALTER TABLE ledger_entry ADD CONSTRAINT ledger_entry_reason_check CHECK (reason IN
    ('start', 'buy', 'sell', 'burn_payout', 'invest', 'auction_sale', 'auction_purchase', 'tax', 'upkeep'));

-- Shared CHECK lists: each rewrite replaces the whole list, so these keep every value in use or
-- announced (social: crew; sitdown, crew_invite) plus the economy's (tax, debt; penalty).
ALTER TABLE news_item DROP CONSTRAINT news_item_kind_check;
ALTER TABLE news_item ADD CONSTRAINT news_item_kind_check
    CHECK (kind IN ('sale', 'auction', 'burn', 'transfer', 'sitdown', 'foreclosure', 'jail', 'market', 'out',
                    'game_over', 'crew', 'tax', 'debt'));
ALTER TABLE game_event DROP CONSTRAINT game_event_type_check;
ALTER TABLE game_event ADD CONSTRAINT game_event_type_check
    CHECK (type IN ('chat', 'dm_request', 'dm_answer', 'news', 'property', 'player', 'auction', 'bid',
                    'sitdown_ended', 'crew', 'game_over', 'sitdown', 'crew_invite', 'penalty'));

-- Auctions: when it started, the street address (looked up once at the start, so settling never
-- calls the parcel API), who passed (final for that auction), and one live auction per property.
ALTER TABLE auction ADD COLUMN started_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE auction ADD COLUMN address text NOT NULL DEFAULT '';
CREATE UNIQUE INDEX auction_live_property_idx ON auction (game_id, bbl) WHERE status = 'live';
CREATE INDEX auction_game_idx ON auction (game_id, status);
CREATE INDEX bid_auction_idx ON bid (auction_id, amount DESC);

CREATE TABLE auction_pass (
    auction_id uuid NOT NULL REFERENCES auction (id) ON DELETE CASCADE,
    player_id  uuid NOT NULL REFERENCES game_player (id) ON DELETE CASCADE,
    at         timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (auction_id, player_id)
);
