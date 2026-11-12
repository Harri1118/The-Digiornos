# NYC property shape: fields by source

Example parcel: **41-29 38 STREET, Queens, NY 11101** (BBL `4002150015`).

- **ZIP** = MapPLUTO shapefile ZIP
- **CSV** = financial roll CSV (the `$select` in `CSV_RAW_LINK`)

| Field | Type | Example value | Meaning | CSV field | ZIP | CSV |
|---|---|---|---|---|:---:|:---:|
| `BBL` | decimal(19,11) | `4002150015` | Parcel ID: borough(1) + block(5) + lot(4). Join key to the financial roll (`parid`) | `parid` | ✓ | ✓ |
| `BoroCode` | integer(10) | `4` | Borough number: 1 Manhattan, 2 Bronx, 3 Brooklyn, 4 Queens, 5 Staten Island | - (1st digit of `parid`) | ✓ | - |
| `Address` | text(39) | `41-29 38 STREET` | House number + street name, as one string (no city/state stored) | `housenum_lo` + `street_name` | ✓ | ✓ |
| `ZipCode` | integer(10) | `11101` | 5-digit ZIP code | `zip_code` | ✓ | ✓ |
| `Borough` | text(2) | `QN` |  | - (1st digit of `parid`) | ✓ | - |
| `AssessTot` | decimal(19,11) | `70800` | Assessed value, total. A fraction of market value, **not** the price | `curacttot` | ✓ | ✓ |
| `AssessLand` | decimal(19,11) | `20580` | Assessed value, land only | `curactland` | ✓ | ✓ |
| `ExemptTot` | decimal(19,11) | `0` | Exempt amount of the assessed value | - (roll has `curactextot`; not in the CSV link) | ✓ | - |
| `curmkttot` | integer | `1180000` | Market value, total: **the property's price** (from the CSV; `AssessTot / r` when the CSV gives none) | `curmkttot` | - | ✓ |
| `curtaxclass` | text | `1` | Tax class. Sets `r`, the assessed share of market value: 0.06 for class 1 (1A-1D), 0.45 for 2, 2A-2C, 3, 4 | `curtaxclass` | - | ✓ |
| `Latitude` | decimal(19,11) | `40.7466363` | Point inside the parcel, WGS84 degrees (map-ready) | - | ✓ | - |
| `Longitude` | decimal(19,11) | `-73.9262542` | Point inside the parcel, WGS84 degrees (map-ready) | - | ✓ | - |
| `XCoord` | integer(10) | `1004684` | Same point, NY State Plane x in US feet | - | ✓ | - |
| `YCoord` | integer(10) | `211305` | Same point, NY State Plane y in US feet | - | ✓ | - |
| `Shape_Area` | decimal(19,11) | `2544.8371233` | Area of the parcel polygon, square feet | - | ✓ | - |
| `LandUse` | text(2) | `01` | PLUTO land-use category, `01`-`11` | - | ✓ | - |
| `BldgClass` | text(2) | `B2` | PLUTO building class (data dictionary, Appendix C) | - | ✓ | - |
| `NumFloors` | decimal | `2` | Floors of the tallest building (0 = no building) | - | ✓ | - |
| `UnitsRes` | integer | `2` | Residential units | - | ✓ | - |
| `YearBuilt` | integer | `1910` | Year built; null when unknown | - | ✓ | - |
| `PropertyType` | text | `One & two family homes` | One of 11 labels: One & two family homes, Multi-family walk-up, Multi-family elevator, Mixed residential + commercial, Commercial & office, Industrial & manufacturing, Transportation & utility, Public facilities & institutions, Open space & recreation, Parking, Vacant land. Derived from `LandUse`, else `BldgClass`, else `curtaxclass`, else inferred (`src/parse/propertyType.ts`) | - | ✓ | ✓ |
| `PropertyTypeSource` | text | `landuse` | What decided `PropertyType`: `landuse`, `bldgclass`, `taxclass` or `inferred` | - | ✓ | ✓ |
| `shape_type` | int32 | `5` (Polygon) |  | - | ✓ | - |
| `bbox` | 4 x float64 | xmin `1004632.255`, ymin `211285.909`, xmax `1004736.649`, ymax `211326.076` |  | - | ✓ | - |
| `num_parts` | int32 | `1` (number of rings) |  | - | ✓ | - |
| `num_points` | int32 | `5` |  | - | ✓ | - |
| `parts` | 1 x int32 | `[0]` (index where each ring starts) |  | - | ✓ | - |
| `points` | 5 x (float64 x, float64 y) | see below | NY State Plane, US feet; first point = last point (closed ring) | - | ✓ | - |

## `points`: the parcel's corners

| # | x (US feet) | y (US feet) |
|---:|---:|---:|
| 1 | 1004736.6493 | 211310.6214 |
| 2 | 1004732.8688 | 211285.9092 |
| 3 | 1004632.2548 | 211301.3635 |
| 4 | 1004636.0353 | 211326.0761 |
| 5 | 1004736.6493 | 211310.6214 |

Point 5 repeats point 1, closing the ring.

Every parcel in the database has an address with at least one letter (house number + street, a street alone such as `CARDER ROAD`, or a PO box) and coordinates; the importer drops the rest: blank addresses, addresses with no letters (`145`) and parcels without coordinates (`src/parse/address.ts`).

`-` in **CSV field**: no matching CSV column. `BoroCode` and `Borough` can be derived from the first digit of `parid`.
