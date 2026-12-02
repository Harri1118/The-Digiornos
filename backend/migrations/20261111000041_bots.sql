-- Built-in server bots (tasks/todo.md #6): rule-based players the server runs, added to a lobby by
-- its host. Each bot is an account of kind 'bot' made for one game and deleted with it (like agent
-- accounts); bots never log in and have no sessions.
ALTER TABLE account DROP CONSTRAINT account_kind_check;
ALTER TABLE account ADD CONSTRAINT account_kind_check CHECK (kind IN ('human', 'agent', 'bot'));

-- A bot's username is its display name ("Joey Meatballs"), and two games may each have one, so
-- usernames are unique among humans and agents only (who log in by them).
ALTER TABLE account DROP CONSTRAINT account_username_key;
CREATE UNIQUE INDEX account_username_key ON account (username) WHERE kind <> 'bot';

-- Which players of a game the server plays, and how well.
CREATE TABLE game_bot (
    player_id  uuid PRIMARY KEY REFERENCES game_player (id) ON DELETE CASCADE,
    game_id    uuid NOT NULL REFERENCES game (id) ON DELETE CASCADE,
    difficulty text NOT NULL CHECK (difficulty IN ('easy', 'normal', 'hard'))
);
CREATE INDEX game_bot_game_idx ON game_bot (game_id);
