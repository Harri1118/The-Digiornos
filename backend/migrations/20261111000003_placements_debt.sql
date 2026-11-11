-- Game over (ERD decisions 9 and 15): the debt rule's clock, and each player's result.

-- When the balance went below $0 (null = not in debt). More than 10 minutes in a row = out (phase 2b).
ALTER TABLE game_player ADD COLUMN in_debt_since timestamptz;

-- One row per player per finished game: the history behind account/profile records.
-- No FK to game: placements outlive the game's data, which is deleted after it ends.
CREATE TABLE placement (
    id          bigserial PRIMARY KEY,
    account_id  uuid REFERENCES account (id) ON DELETE SET NULL,  -- humans
    profile_id  text REFERENCES profile (id),                     -- agents (their account is deleted)
    place       int NOT NULL CHECK (place >= 1),                  -- 1 = winner
    players     int NOT NULL CHECK (players >= place),            -- out of how many
    net_worth   bigint NOT NULL,                                  -- cash + property value at the end
    ended_by    text NOT NULL CHECK (ended_by IN ('time_limit', 'last_standing')),
    out_reason  text CHECK (out_reason IN ('flipped', 'debt')),   -- null = still in at the end
    game_hours  int NOT NULL CHECK (game_hours >= 0),
    finished_at timestamptz NOT NULL DEFAULT now(),
    -- Written with exactly one owner (a human's account or an agent's profile). At most one is
    -- enforced rather than exactly one: when a human deletes their account later, account_id goes
    -- NULL and the row stays, so the other players' records (place out of N) still add up.
    CHECK (account_id IS NULL OR profile_id IS NULL)
);
CREATE INDEX placement_profile_idx ON placement (profile_id, finished_at DESC);
CREATE INDEX placement_account_idx ON placement (account_id, finished_at DESC);
