# Sample parcel data

A small slice of the real sources (3,058 NYC parcels, every 280th one the build accepts, across all five
boroughs) so the parcel API builds in about a second without downloading MapPLUTO (~150 MB) or the
prices roll (~115 MB). `docker compose up` uses it; natively:

```sh
ZIP_LINK=file://$PWD/sample/locations.zip CSV_RAW_LINK=file://$PWD/sample/prices.csv bun run start
```

- `locations.zip`: MapPLUTO shapefile (`.shp`, `.shx`, `.dbf` with every field, `.prj`, `.cpg`).
- `prices.csv`: the prices roll's header and its rows for those parcels.

Regenerate from the full files (needs the `zip` command):

```sh
bun scripts/make_sample.ts path/to/MapPLUTO.zip path/to/prices.csv [every=280]
```

Sources: **NYC Department of City Planning, MapPLUTO** and **NYC Department of Finance, Property
Valuation and Assessment Data** (NYC Open Data, dataset `8y4t-faws`).
