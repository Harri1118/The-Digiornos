# Parcel optimization plan (parcel API)

**Status:** plan only, not started (2026-11-11). Proceed only when a feature needs it (see "Do we need it now?").

## Goal

Do all the heavy geometry and search work **once, in the parcel API's database build**, so the backend can pick any parcel and read ready-made optimization data with plain lookups and no extra work. Parcel data is static between builds (the backend never modifies a parcel's geometry or attributes; only game state changes, and that lives in Postgres), so everything below can be precomputed.

```
parcel API build (once)             backend (per game)                     webapp
────────────────────────            ──────────────────────────             ───────────────
MapPLUTO + prices CSV               picks parcels (start / market)         draws polygons
  → properties (as today)             → copies the precomputed rows        no projection,
  → parcel_geometry (Web Mercator)      into its own SQLite store          no simplification,
  → parcel_rtree   (spatial index)    → serves them with game state        no geometry math
  → parcel_lod     (zoom levels)        (owner / health from Postgres)
  → parcel_search  (address text)
```

## What to add to the parcel API's SQLite (`locations.sqlite`)

All new tables are built in the existing build worker (`setupDb` → `constructRows*` → `fillMissingValues`), after the fill step, on local disk, then installed with the database as today. Bump `SCHEMA_VERSION` (and its `SCHEMA_CHANGES` note) so deployed volumes rebuild.

### 1. `parcel_geometry`: the outline, pre-projected

| Column | Type | Meaning |
|---|---|---|
| `BBL` | INTEGER PRIMARY KEY | Same key as `properties` |
| `cx`, `cy` | REAL | Label point (inside the parcel), Web Mercator (EPSG:3857) |
| `minx`, `miny`, `maxx`, `maxy` | REAL | Bounding box, Web Mercator |
| `vertex_count` | INTEGER | Vertices in the full outline |
| `rings` | TEXT | Full outline as JSON rings `[[[x,y],…],…]`, Web Mercator, rounded to 0.01 m |

- **Projection:** NY State Plane Long Island (EPSG:2263, US feet; the `points`/`parts` the importer already decodes) to WGS84, using the Lambert Conformal Conic 2SP inverse (NAD83; the ~1 m NAD83/WGS84 difference is ignored), then to Web Mercator. A small, pure, tested module (`src/geo/project.ts`). **Check:** each parcel's existing `Latitude`/`Longitude` must fall inside its projected polygon (test on a sample plus a build-time count of failures).
- **Rings:** split by `parts`; keep the shapefile winding (clockwise outer, counter-clockwise holes), which is also ArcGIS's, so multi-polygons and holes need no conversion.
- **Label point:** the area-weighted centroid of the largest ring; if that falls outside (L-shaped lots), use `Latitude`/`Longitude` projected.

### 2. `parcel_rtree`: the spatial index

```sql
CREATE VIRTUAL TABLE parcel_rtree USING rtree(id, minx, maxx, miny, maxy);  -- id = BBL, Web Mercator bbox
```

Answers "which parcels are in this area" in milliseconds over all 856k parcels:
- **Map viewport / exploration:** every parcel in the visible extent (`maxx >= ? AND minx <= ? AND maxy >= ? AND miny <= ?`), joined with `CROSS JOIN` so SQLite starts from the index.
- **Near a point:** a box around the point, then exact distance on the few candidates (replaces the in-memory 0.5-mile grid in `starting.ts`, `buildHomeIndex`, and the latitude-band scans in `fillMissing.ts`).
- **Starting properties and market listings near players**, with no full-table scan at boot.

### 3. `parcel_lod`: zoom-level outlines (optional, add only if payloads get large)

| Column | Type | Meaning |
|---|---|---|
| `BBL` | INTEGER | Parcel |
| `level` | INTEGER | Zoom band, e.g. 12 / 14 / 16 (city / borough / street) |
| `rings` | TEXT | Outline with vertices closer than ~1 pixel at that zoom dropped (rings stay closed, ≥ 4 points); NULL when the parcel is under a pixel there |

PRIMARY KEY (`BBL`, `level`). Parcels smaller than a pixel at a level are drawn as a 1-pixel square at (`cx`, `cy`) instead, so every parcel stays visible when zoomed out (the reference project's approach). Full-detail outlines stay in `parcel_geometry`.

### 4. `parcel_search`: address search

The R-tree searches by **location**, not by text, so typing "37 West 74" needs a separate text index:

```sql
CREATE VIRTUAL TABLE parcel_search USING fts5(
  Address, Borough, ZipCode,
  content='properties', content_rowid='BBL', prefix='2 3'
);
```

- **Prefix search:** "37 west 7" matches "37 WEST 74 STREET". Ranked by bm25, optionally narrowed by borough / ZIP.
- **Search this area** combines both indexes: FTS5 for the text, `parcel_rtree` for the visible map extent.

## New parcel API endpoints

| Endpoint | Returns |
|---|---|
| `POST /properties?geometry=full\|lod&level=N` | Today's parcels plus `geometry: { cx, cy, bbox, rings }` from the tables above (no geometry param = unchanged response) |
| `GET /within?bbox=minx,miny,maxx,maxy&limit=N` | Parcels in a Web Mercator box (R-tree), capped, with `exceeded: true` when there are more |
| `GET /nearby?lat=&lon=&miles=&limit=` | Parcels near a point, nearest first (R-tree + exact distance) |
| `GET /search?q=&borough=&zip=&bbox=&limit=` | Address search (FTS5, optionally inside a box) |

Same `{ error }` style, `/health` unaffected, all read-only.

## Backend ingestion (no extra work on its side)

- When parcels enter a game (join, market refresh), the backend already calls `POST /properties`; it adds `?geometry=full` and stores the returned `geometry` next to the parcel JSON in its SQLite store (one extra column, or a `parcel_geometry` copy for the game's parcels only).
- Events and `POST /games/:id/parcels` pass `geometry` through unchanged, so the webapp draws Web Mercator rings directly: **no client-side projection, no simplification**.
- Later, if the map shows **all** of NYC (exploration), the backend proxies `/within` and `/search` (with the session check), or serves a FeatureServer-style tile endpoint over its own copy, adding the reference project's tile split, quantization and LRU cache keyed by the game's property version.

## Size and build-time estimate (856,159 parcels)

| Table | Estimate |
|---|---|
| `parcel_geometry` | ~200–300 MB (JSON rings; ~20 vertices per parcel on average) |
| `parcel_rtree` | ~40–60 MB |
| `parcel_lod` (3 levels) | ~150–250 MB, only if added |
| `parcel_search` | ~30–50 MB |

The current database is 258 MB after VACUUM, so roughly 2–3× larger in total; the Railway volume is 50 GB. Build time: projection and inserts are linear (est. 20–60 s more locally); measure on Railway, where the build already logs each phase's time.

## Verification

- Unit tests: the projection (known points, round trip, Latitude/Longitude inside the polygon), ring splitting with holes and multi-part parcels, label points, LOD simplification (closed rings, ≥ 4 points, never larger than the input), FTS prefix and ranking.
- Build: a sample build (every 40th record), then a full build; log counts and time per new phase; a built-DB test that every parcel has a geometry row and an R-tree entry, and that the projection-failure count is 0 (or reported with examples).
- Endpoints: `/within` and `/nearby` match a brute-force scan on a sample; `/search` finds the dev and game parcels; timings at p50/p95.
- End to end: a game's parcels arrive in the webapp with Web Mercator rings, and the map draws them with no projection code running in the browser.

## Do we need it now?

**For the current scope, no.** The opponents in the upcoming test run are AI agents, which don't render a map. Humans see only the game's own properties: about 28 starting properties plus 5–15 market listings every 10–15 minutes, so ~200 polygons at most, which the client-side layer (being built now: projection in the browser, cached per BBL) handles comfortably.

It becomes worth building when either of these is wanted:
1. **Address search** for players ("find 37 West 74 Street"): needs `parcel_search` (FTS5), plus `parcel_rtree` for "search this area". This is the most useful next step and the smallest one (tables 2 and 4, about a day).
2. **Showing all of NYC on the map** (exploring parcels outside the game): needs everything above, plus the backend tile endpoint.

Until then: no work, no schema bump.
