-- Guest "Play now" (tasks/todo.md #7): a temporary account made with one click, no signup. A guest
-- is a person playing in the browser, so its kind stays 'human' (every game rule about humans
-- applies as is); the flag only says how long the account lives (auth/guests.rs: deleted once it
-- has no game left and has been idle for GUEST_IDLE_HOURS) and what it may not do (log in, MCP,
-- admin; one game at a time).
ALTER TABLE account ADD COLUMN guest boolean NOT NULL DEFAULT false;
ALTER TABLE account ADD CONSTRAINT account_guest_human CHECK (NOT guest OR kind = 'human');
-- The cleanup scans guests only.
CREATE INDEX account_guest_idx ON account (created_at) WHERE guest;
