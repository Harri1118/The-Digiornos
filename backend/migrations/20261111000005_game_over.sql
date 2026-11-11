-- Game over (integration plan): who is out and why, how the game ended, and its news + event.

-- Why a player is out (null = still in): they Flipped, or stayed in debt for over 10 minutes.
ALTER TABLE game_player ADD COLUMN out_reason text CHECK (out_reason IN ('flipped', 'debt'));

-- How an ended game ended, so its standings can be rebuilt the same way until it's torn down.
ALTER TABLE game ADD COLUMN ended_by text CHECK (ended_by IN ('time_limit', 'last_standing'));

-- News: a player going out, and the end of the game.
ALTER TABLE news_item DROP CONSTRAINT news_item_kind_check;
ALTER TABLE news_item ADD CONSTRAINT news_item_kind_check
    CHECK (kind IN ('sale', 'auction', 'burn', 'transfer', 'sitdown', 'foreclosure', 'jail', 'market', 'out', 'game_over'));

-- Realtime: the final standings.
ALTER TABLE game_event DROP CONSTRAINT game_event_type_check;
ALTER TABLE game_event ADD CONSTRAINT game_event_type_check
    CHECK (type IN ('chat', 'dm_request', 'dm_answer', 'news', 'property', 'player', 'auction', 'bid',
                    'sitdown_ended', 'crew', 'game_over'));
