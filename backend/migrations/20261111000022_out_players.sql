-- Out players (economy.md §1b): when a player goes out (Flip, or 10+ minutes in debt) their properties go back
-- on the market, their live auctions are cancelled, and their bids elsewhere are void (kept, ignored).
ALTER TABLE auction DROP CONSTRAINT auction_status_check;
ALTER TABLE auction ADD CONSTRAINT auction_status_check
    CHECK (status IN ('live', 'sold', 'no_bids', 'fell_through', 'cancelled'));
ALTER TABLE bid ADD COLUMN voided_at timestamptz;

-- Shared CHECK list: 20 rewrote it after realtime's 18, without 18's `presence`; put it back. Every value
-- in use or announced (realtime: presence; social: sitdown, crew_invite; economy: penalty).
ALTER TABLE game_event DROP CONSTRAINT game_event_type_check;
ALTER TABLE game_event ADD CONSTRAINT game_event_type_check
    CHECK (type IN ('chat', 'dm_request', 'dm_answer', 'news', 'property', 'player', 'auction', 'bid',
                    'sitdown_ended', 'crew', 'game_over', 'sitdown', 'crew_invite', 'penalty', 'presence'));
