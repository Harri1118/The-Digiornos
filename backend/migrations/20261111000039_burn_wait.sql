-- Insurance waiting period: an owner can't burn a property until they've held it
-- BURN_WAIT_GAME_HOURS in-game hours (rules.rs). acquired_at = when the current owner got it
-- (join → reset to the game's start, buy, auction win, transfer); NULL while it has no owner.
ALTER TABLE game_property ADD COLUMN acquired_at timestamptz;

-- Properties owned in games already under way: held since the start (or now, in the lobby).
UPDATE game_property p SET acquired_at = COALESCE(g.started_at, now())
FROM game g WHERE g.id = p.game_id AND p.owner_player_id IS NOT NULL;
