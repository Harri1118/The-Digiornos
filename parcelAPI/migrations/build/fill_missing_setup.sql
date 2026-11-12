-- Build-time scaffolding for the fill step (src/parse/fillMissing.ts), not part of the schema:
-- created at the start of the fill and dropped at its end (fill_missing_teardown.sql).

-- Covering index for the "nearby parcels" scans (made the fill ~124 s -> ~17 s).
CREATE INDEX properties_latitude
ON properties (Latitude, Longitude, BoroCode, ZipCode, curmkttot, AssessTot, AssessLand, curtaxclass);

-- The parcels still without a price, refilled pass by pass.
CREATE TEMP TABLE missing (BBL INTEGER PRIMARY KEY);
