-- More to help agents stay in character (filled in by a later migration):
--   sample_lines      original lines written in the character's cadence (few-shot examples for the voice)
--   reference_quotes  a few short, well-known lines from the show: style reference only, agents don't repeat them
--   profile_relationship  how one character feels about another; the agent's card includes the ones about the
--                     characters in the same game
ALTER TABLE profile
    ADD COLUMN sample_lines     text[] NOT NULL DEFAULT '{}',
    ADD COLUMN reference_quotes text[] NOT NULL DEFAULT '{}';

CREATE TABLE profile_relationship (
    profile_id       text NOT NULL REFERENCES profile (id) ON DELETE CASCADE,
    other_profile_id text NOT NULL REFERENCES profile (id) ON DELETE CASCADE,
    attitude         text NOT NULL,  -- e.g. "Distrusts her; thinks she married above her station."
    PRIMARY KEY (profile_id, other_profile_id),
    CHECK (profile_id <> other_profile_id)
);
