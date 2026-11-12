-- Income (tasks/contracts/economy.md §2b): every INCOME_INTERVAL (30 real seconds) each player still in the
-- game is paid INCOME_RATE of the worth of the properties they own (burnt ones earn nothing).

-- The last income tick paid (0 = none yet). Bumped in the same transaction as the payouts, so a restart
-- never pays a tick twice (missed ticks are caught up, at most INCOME_MAX_CATCH_UP of them).
ALTER TABLE game ADD COLUMN income_ticks_paid int NOT NULL DEFAULT 0;

-- Ledger reason 'income'. Its game_hour holds the income tick number, so the unique index on
-- (game_id, player_id, reason, game_hour) makes a double payout impossible too.
-- The list keeps every reason from 20_economy.
ALTER TABLE ledger_entry DROP CONSTRAINT ledger_entry_reason_check;
ALTER TABLE ledger_entry ADD CONSTRAINT ledger_entry_reason_check CHECK (reason IN
    ('start', 'buy', 'sell', 'burn_payout', 'invest', 'auction_sale', 'auction_purchase', 'tax', 'upkeep', 'income'));
