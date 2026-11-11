-- Social (tasks/contracts/social.md): DM requests with a pitch, the agent chat pace, crew/invite
-- uniqueness, message cursors, and the new news kind + event types.

-- A DM starts as a request with a short pitch ("wants to talk business: …").
ALTER TABLE dm_thread ADD COLUMN pitch text NOT NULL DEFAULT '';

-- Agents wait 5 s between chat messages (DMs, DM requests, sitdown messages, shared cards).
ALTER TABLE account ADD COLUMN last_message_at timestamptz;

-- Crew names are unique per game, case-insensitive; one pending invite per crew and player.
CREATE UNIQUE INDEX crew_name_idx ON crew (game_id, lower(name));
CREATE UNIQUE INDEX crew_invite_pending_idx ON crew_invite (crew_id, to_player_id) WHERE status = 'pending';
CREATE INDEX crew_invite_to_idx ON crew_invite (to_player_id) WHERE status = 'pending';

-- Message pages walk back by (sent_at, id).
CREATE INDEX chat_message_dm_idx ON chat_message (dm_thread_id, sent_at, id) WHERE dm_thread_id IS NOT NULL;
CREATE INDEX chat_message_sitdown_idx ON chat_message (sitdown_id, sent_at, id) WHERE sitdown_id IS NOT NULL;
CREATE INDEX sitdown_member_player_idx ON sitdown_member (player_id);

-- Sitdown system lines ("X has joined the sit-down.", "X has left the sit-down.").
ALTER TABLE chat_message DROP CONSTRAINT chat_message_kind_check;
ALTER TABLE chat_message ADD CONSTRAINT chat_message_kind_check CHECK (kind IN ('text', 'sticker', 'card', 'system'));

-- A sitdown ends when its caller goes out of the game (flips, or out on debt), whichever code path
-- sets out_reason: the same cleanup as a Salute (ended_at, messages deleted, a sitdown_ended event
-- for the members still in it or still asked).
CREATE FUNCTION end_sitdowns_of_out_caller() RETURNS trigger AS $$
DECLARE
    s record;
BEGIN
    FOR s IN SELECT id, game_id FROM sitdown WHERE caller_player_id = NEW.id AND ended_at IS NULL LOOP
        UPDATE sitdown SET ended_at = now() WHERE id = s.id;
        DELETE FROM chat_message WHERE sitdown_id = s.id;
        INSERT INTO game_event (game_id, type, payload, audience)
        VALUES (s.game_id, 'sitdown_ended',
                jsonb_build_object('sitdown_id', s.id, 'by_player_id', NULL, 'reason', 'caller_out'),
                ARRAY(SELECT player_id FROM sitdown_member
                      WHERE sitdown_id = s.id AND status IN ('invited', 'joined')));
    END LOOP;
    RETURN NEW;
END
$$ LANGUAGE plpgsql;

CREATE TRIGGER game_player_out_ends_sitdowns
    AFTER UPDATE OF out_reason ON game_player
    FOR EACH ROW WHEN (OLD.out_reason IS NULL AND NEW.out_reason IS NOT NULL)
    EXECUTE FUNCTION end_sitdowns_of_out_caller();

-- news_item.kind `crew` and game_event.type `sitdown`, `crew_invite` are already in the shared
-- CHECK lists (migrations 20 and 22), so this migration leaves those lists alone.
