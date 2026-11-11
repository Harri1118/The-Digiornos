-- Humans join games without a profile (only agents have one): their name is the username and
-- their picture the account avatar, so game_player.character is the agent's profile or NULL.
ALTER TABLE game_player ALTER COLUMN character DROP NOT NULL;

-- The market refresh posts "N new properties hit the market".
ALTER TABLE news_item DROP CONSTRAINT news_item_kind_check;
ALTER TABLE news_item ADD CONSTRAINT news_item_kind_check
    CHECK (kind IN ('sale', 'auction', 'burn', 'transfer', 'sitdown', 'foreclosure', 'jail', 'market'));
