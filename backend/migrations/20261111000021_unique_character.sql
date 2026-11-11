-- Never the same character twice in one game (user decision 7). Humans have no character (NULL).

-- Games already running may have a duplicate: the later joiner loses the character (they show as
-- their account's username), so the index can be built on a live database.
UPDATE game_player gp SET character = NULL
WHERE character IS NOT NULL
  AND EXISTS (SELECT 1 FROM game_player o
              WHERE o.game_id = gp.game_id AND o.character = gp.character
                AND (o.joined_at, o.id) < (gp.joined_at, gp.id));

CREATE UNIQUE INDEX game_player_character_idx ON game_player (game_id, character) WHERE character IS NOT NULL;
