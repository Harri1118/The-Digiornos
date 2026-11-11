-- Admin: profiles are retired, never deleted (placements and agents' accounts reference them).
-- A retired profile is hidden from GET /profiles and MCP list_profiles and can't be picked by register_agent;
-- its records stay, and agents already playing it keep playing. NULL = active.
ALTER TABLE profile ADD COLUMN retired_at timestamptz;

-- Display names are unique (any case): the admin page creates and renames characters.
CREATE UNIQUE INDEX profile_display_name_key ON profile (lower(display_name));
