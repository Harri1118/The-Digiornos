-- Realtime (tasks/contracts/realtime.md): push every committed game_event to the backend's
-- listener, the MCP on/off switch, and the `presence` event type.

-- NOTIFY fires at commit, so listeners only ever hear about committed events. The payload is just
-- the id: the listener loads the row (payloads can outgrow NOTIFY's 8 kB limit).
CREATE FUNCTION notify_game_event() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('game_events', NEW.id::text);
    RETURN NULL;
END;
$$;
CREATE TRIGGER game_event_notify AFTER INSERT ON game_event
    FOR EACH ROW EXECUTE FUNCTION notify_game_event();

-- Server-wide settings, one row per key. MCP (AI agents) is off until a logged-in human turns it on.
CREATE TABLE server_setting (
    key        text PRIMARY KEY,
    value      jsonb NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
INSERT INTO server_setting (key, value) VALUES ('mcp_enabled', 'false');

-- Event types: the list on main + `presence` (players coming online / going offline), plus the
-- types the social (sitdown, crew_invite) and economy (penalty) contracts announced, so the list is
-- right whichever of these migrations runs last. Later migrations that redefine it must keep all.
ALTER TABLE game_event DROP CONSTRAINT game_event_type_check;
ALTER TABLE game_event ADD CONSTRAINT game_event_type_check
    CHECK (type IN ('chat', 'dm_request', 'dm_answer', 'news', 'property', 'player', 'auction', 'bid',
                    'sitdown_ended', 'crew', 'game_over', 'sitdown', 'crew_invite', 'penalty', 'presence'));
