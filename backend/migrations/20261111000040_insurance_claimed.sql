-- One insurance claim per ownership: once its owner has burnt a property, they can't burn it
-- again while they own it (repairing doesn't reset it). Cleared whenever the owner changes
-- (buy, transfer, auction win, an out player's release), so false whenever it has no owner.
-- Games under way start at false: nothing recorded who burnt a property before this.
ALTER TABLE game_property ADD COLUMN insurance_claimed boolean NOT NULL DEFAULT false;
