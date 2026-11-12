-- A game also ends once every human who joined it is out (the agents would otherwise play on alone,
-- forever in a dev game). Games with no human at all (agents only) still play to the end.
ALTER TABLE game DROP CONSTRAINT game_ended_by_check;
ALTER TABLE game ADD CONSTRAINT game_ended_by_check
    CHECK (ended_by IN ('time_limit', 'last_standing', 'humans_out'));
ALTER TABLE placement DROP CONSTRAINT placement_ended_by_check;
ALTER TABLE placement ADD CONSTRAINT placement_ended_by_check
    CHECK (ended_by IN ('time_limit', 'last_standing', 'humans_out'));
