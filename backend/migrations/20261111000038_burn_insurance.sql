-- Investment since the last burn isn't insured: the worth investments have added to a property
-- since it last burned. Burning pays BURN_MARKUP x max(0, worth - uninsured) and resets it to 0.
-- It belongs to the property, so it stays when the property changes hands.
ALTER TABLE game_property ADD COLUMN uninsured bigint NOT NULL DEFAULT 0;
