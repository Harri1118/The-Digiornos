import { Database } from "bun:sqlite";
import { basename } from "node:path";

// Distances are in miles. One degree of latitude is ~69 miles everywhere; one degree of longitude is
// ~52.4 miles at NYC's latitude (69.17 x cos 40.7°). Kept as SQL real literals: a JS number 69.0
// would print as "69", and SQLite's 1 / 69 is integer division (= 0), which shrinks the search to nothing.
const MILES_PER_LAT = "69.0";
const MILES_PER_LON = "52.4";

// Parcels without a ZIP code get the most common ZIP code among the parcels within :miles in the same
// borough (so a pier or an island doesn't take a ZIP from across the water).
const FILL_ZIP = `
UPDATE properties
SET ZipCode = (
    SELECT n.ZipCode
    FROM properties n
    WHERE n.ZipCode IS NOT NULL
      AND n.BoroCode = properties.BoroCode
      AND n.Latitude  BETWEEN properties.Latitude  - :miles / ${MILES_PER_LAT} AND properties.Latitude  + :miles / ${MILES_PER_LAT}
      AND n.Longitude BETWEEN properties.Longitude - :miles / ${MILES_PER_LON} AND properties.Longitude + :miles / ${MILES_PER_LON}
      -- the box above uses the latitude index; this keeps a circle
      AND ((n.Latitude - properties.Latitude) * ${MILES_PER_LAT}) * ((n.Latitude - properties.Latitude) * ${MILES_PER_LAT})
        + ((n.Longitude - properties.Longitude) * ${MILES_PER_LON}) * ((n.Longitude - properties.Longitude) * ${MILES_PER_LON}) <= :miles * :miles
    GROUP BY n.ZipCode
    ORDER BY COUNT(*) DESC, n.ZipCode
    LIMIT 1
)
WHERE ZipCode IS NULL`;

// 1 mile first; parcels with no ZIP code that close (e.g. landfill or marsh) look 3 miles out.
const ZIP_SEARCH_MILES = [1, 3];

// One pass of the price estimate. Every parcel in \`missing\` that still
// has no price gets one from comparable priced parcels within :miles, if there are at least 5:
//   AssessTot  = its own value if it has one, else the neighbors' average +/- 5%
//   AssessLand = its own value if it has one, else the neighbors' average, with the same +/- 5%
//   curmkttot  = AssessTot / r, r = 0.06 for tax class 1 (1A-1D), else 0.45
// ExemptTot is left as it is: exemptions belong to the owner (e.g. a church or a senior) and have
// no relation to r, so there is nothing to estimate them from.
const ESTIMATE_PASS = `
WITH targets AS (
    -- Parcels still missing a price in this pass
    SELECT t.BBL, t.Latitude, t.Longitude, t.curtaxclass
    FROM missing m JOIN properties t ON t.BBL = m.BBL
    WHERE t.curmkttot IS NULL OR t.curmkttot = 0
),
neighbors AS MATERIALIZED (
    -- Priced parcels within :miles, searched once per pass and stored (it's read twice below).
    -- Only real values: never a parcel that was itself estimated.
    SELECT t.BBL, n.curtaxclass AS n_class, n.AssessTot, n.AssessLand
    FROM targets t
    JOIN properties n
      ON n.Latitude  BETWEEN t.Latitude  - :miles / ${MILES_PER_LAT} AND t.Latitude  + :miles / ${MILES_PER_LAT}
     AND n.Longitude BETWEEN t.Longitude - :miles / ${MILES_PER_LON} AND t.Longitude + :miles / ${MILES_PER_LON}
    WHERE n.curmkttot > 0 AND n.AssessTot > 0 AND n.AssessLand > 0 AND n.curtaxclass IS NOT NULL
      AND n.BBL NOT IN (SELECT BBL FROM missing)
      AND ((n.Latitude - t.Latitude) * ${MILES_PER_LAT}) * ((n.Latitude - t.Latitude) * ${MILES_PER_LAT})
        + ((n.Longitude - t.Longitude) * ${MILES_PER_LON}) * ((n.Longitude - t.Longitude) * ${MILES_PER_LON}) <= :miles * :miles
),
class_rank AS (
    -- Each neighbor tax class per parcel, ranked by how many neighbors have it (rank 1 = most common).
    SELECT BBL, n_class, ROW_NUMBER() OVER (PARTITION BY BBL ORDER BY COUNT(*) DESC, n_class) AS rank
    FROM neighbors
    GROUP BY BBL, n_class
),
classes AS MATERIALIZED (
    -- The parcel's own tax class; without one, the most common class among its neighbors.
    SELECT t.BBL, COALESCE(t.curtaxclass, cr.n_class) AS cls
    FROM targets t
    LEFT JOIN class_rank cr ON cr.BBL = t.BBL AND cr.rank = 1
),
estimates AS (
    -- Average only neighbors with the same r: a 6% assessment and a 45% one don't average.
    SELECT c.BBL, c.cls,
        CASE WHEN c.cls LIKE '1%' THEN 0.06 ELSE 0.45 END AS r,
        AVG(nb.AssessTot) AS avg_tot,
        AVG(nb.AssessLand) AS avg_land,
        -- One random factor per parcel in [0.95, 1.05): RANDOM() is a 64-bit integer, so / 2^63 gives [-1, 1)
        1 + (RANDOM() / 9223372036854775808.0) * 0.05 AS variance
    FROM classes c
    JOIN neighbors nb ON nb.BBL = c.BBL AND (nb.n_class LIKE '1%') = (c.cls LIKE '1%')
    WHERE c.cls IS NOT NULL
    GROUP BY c.BBL
    HAVING COUNT(*) >= 5
)
UPDATE properties
SET AssessTot  = CASE WHEN properties.AssessTot  > 0 THEN properties.AssessTot  ELSE CAST(ROUND(e.avg_tot  * e.variance) AS INTEGER) END,
    AssessLand = CASE WHEN properties.AssessLand > 0 THEN properties.AssessLand ELSE CAST(ROUND(e.avg_land * e.variance) AS INTEGER) END,
    curmkttot  = CAST(ROUND(
                   (CASE WHEN properties.AssessTot > 0 THEN properties.AssessTot ELSE ROUND(e.avg_tot * e.variance) END) / e.r
                 ) AS INTEGER),
    curtaxclass = e.cls
FROM estimates e
WHERE properties.BBL = e.BBL`;

// Each pass widens the search for the parcels the previous one couldn't fill (too few neighbors).
const SEARCH_MILES = [0.25, 1, 3, 10];

// Step 4c (transaction 3): complete the table. Fills missing ZIP codes from the parcels around them,
// then gives every parcel still without a price an estimate from comparable priced parcels nearby.
// A temporary index on Latitude keeps each neighbor search to a narrow band instead of the whole table. It
// also holds every column the searches read, so a candidate in the band never needs its table row: a 1-mile
// band is ~50k parcels per target, and fetching each row (with its shape BLOB) was ~95% of this step's time
// (124 s -> 17 s locally, far more on Railway's network volume).
// `onStep` is told each step as it starts (the build's /health phase); every step is logged with its time.
export function fillMissingValues(dbPath: string, onStep: (step: string) => void = () => {}): void{
  const label = basename(dbPath);
  const db = new Database(dbPath);
  db.run("PRAGMA synchronous = OFF");
  console.log(`[${label}] Filling in missing ZIP codes and prices...`);
  const started = performance.now();
  // Runs one step, logging what it did and how long it took.
  const step = <T>(name: string, run: () => T, result: (value: T) => string): T => {
    onStep(name);
    const t = performance.now();
    const value = run();
    console.log(`[${label}]   ${name}: ${result(value)} in ${((performance.now() - t) / 1000).toFixed(1)} s`);
    return value;
  };
  const counts = { zips: 0, zipsLeft: 0, missing: 0, estimated: [] as number[], left: 0 };
  const countWhere = (where: string) => (db.query(`SELECT COUNT(*) AS n FROM properties WHERE ${where}`).get() as { n: number }).n;
  db.run("BEGIN");
  try {
    step("latitude index", () => db.run(`
      CREATE INDEX properties_latitude
      ON properties (Latitude, Longitude, BoroCode, ZipCode, curmkttot, AssessTot, AssessLand, curtaxclass)`), () => "built");
    const noZip = countWhere("ZipCode IS NULL");
    const fillZip = db.prepare(FILL_ZIP);
    for (const miles of ZIP_SEARCH_MILES) {
      // .changes counts every row the UPDATE touched, including those left without a ZIP: count what's filled.
      const before = countWhere("ZipCode IS NULL");
      step(`ZIP pass within ${miles} mi`, () => fillZip.run({ ":miles": miles }), () => `${(before - countWhere("ZipCode IS NULL")).toLocaleString()} filled`);
    }
    counts.zipsLeft = countWhere("ZipCode IS NULL");
    counts.zips = noZip - counts.zipsLeft;

    db.run("CREATE TEMP TABLE missing (BBL INTEGER PRIMARY KEY)");
    counts.missing = db.run("INSERT INTO missing SELECT BBL FROM properties WHERE curmkttot IS NULL OR curmkttot = 0").changes;
    const pass = db.prepare(ESTIMATE_PASS);
    for (const miles of SEARCH_MILES) {
      counts.estimated.push(step(`price pass within ${miles} mi`, () => pass.run({ ":miles": miles }).changes, (n) => `${n.toLocaleString()} estimated`));
    }
    counts.left = countWhere("curmkttot IS NULL OR curmkttot = 0");

    db.run("DROP TABLE missing");
    db.run("DROP INDEX properties_latitude");
    db.run("COMMIT");
  } catch (error) {
    db.run("ROLLBACK");
    throw error;
  } finally {
    db.close();
  }
  const perPass = SEARCH_MILES.map((miles, i) => `${counts.estimated[i]!.toLocaleString()} within ${miles} mi`).join(", ");
  console.log(
    `[${label}] Done: ${counts.zips.toLocaleString()} ZIP codes filled in (${counts.zipsLeft.toLocaleString()} left).` +
    ` Estimated ${counts.estimated.reduce((a, b) => a + b, 0).toLocaleString()} of ${counts.missing.toLocaleString()} missing prices (${perPass});` +
    ` ${counts.left.toLocaleString()} still without a price. Took ${((performance.now() - started) / 1000).toFixed(1)} s.`,
  );
}
