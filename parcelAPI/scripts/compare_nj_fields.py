"""Compare the NJ Newark-area parcel fields with our parcel primitive.

Research tool, not part of the parcel API build. Answers, per county and for all counties together:
  1. overlap: which primitive fields an NJ field fills (direct / renamed / derived), with fill rates;
  2. missing: primitive fields with no NJ source, or filled < 50% in some county;
  3. unique:  NJ fields with no primitive counterpart (type, fill rate, 3 sample values).

The primitive's field list is read from the code: the `CREATE TABLE properties` in
parcelAPI/migrations/001_properties.sql. The API serializes exactly that table (api.ts: `SELECT * FROM
properties`, PropertyJSON = PropertyDTO with parts/points decoded), so the migration is the source of truth.
The NJ ↔ primitive mapping below (MAPPING) is the judgement part; edit it there.

Input: the output of clip_newark_area.py (<dir>/newark_area.gpkg). The data is untrusted: pyogrio parses it,
nothing in it is executed. Owner names and mailing addresses are never sampled (clip_newark_area.py already
drops them; PERSONAL is a second guard).

Setup (a venv outside the repo): python3 -m venv /tmp/nj-venv && /tmp/nj-venv/bin/pip install pyogrio geopandas
Run from the repo root:
    /tmp/nj-venv/bin/python3 -I parcelAPI/scripts/compare_nj_fields.py parcelAPI/data/nj/newark-area
Writes ref/nj-field-comparison.md and ref/nj-field-comparison.json (repo root).
"""
import json
import os
import re
import sys
from pathlib import Path

import pandas as pd
import pyogrio

REPO = Path(__file__).resolve().parents[2]
MIGRATION = REPO / "parcelAPI" / "migrations" / "001_properties.sql"
PERSONAL = {"OWNER_NAME", "ST_ADDRESS", "CITY_STATE", "ZIP_CODE", "ZIP5", "ZIP_PLUS4"}
# Columns clip_newark_area.py adds (computed from the geometry or the run); not NJ fields, never "unique".
CLIP_COLUMNS = {"centroid_x_ft", "centroid_y_ft", "centroid_lat", "centroid_lon", "dist_km", "area_sqft",
                "dup_pin", "COUNTY_NAME"}
# MOD-IV writes 0 for "unknown" in these: a 0 does not count as filled.
ZERO_IS_EMPTY = {"YR_CONSTR", "SALE_PRICE", "CALC_ACRE", "DWELL", "COMM_DWELL", "LAST_YR_TX"}

# primitive field -> (kind, NJ fields it comes from, how). kind: direct | renamed | derived | missing.
# "geometry" stands for the parcel polygon; centroid_*/area_sqft are clip_newark_area.py's values from it.
MAPPING = {
    "BBL": ("derived", ["PAMS_PIN", "MUN", "BLOCK", "LOT"], "PAMS_PIN = MUN(4: county 2 + muni 2) _ BLOCK _ LOT [_ QCODE]; block/lot "
            "can have decimals (4.02) and QCODE letters (C0001), so it is a TEXT key, not an integer"),
    "BoroCode": ("renamed", ["MUN"], "4-digit county+municipality code (e.g. 0714 Newark), the BoroCode analogue"),
    "Borough": ("renamed", ["MUN_NAME", "COUNTY_NAME"], "municipality name (and county)"),
    "Address": ("renamed", ["PROP_LOC"], "property location, e.g. '44 DEWEY ST'"),
    "ZipCode": ("missing", [], "MOD-IV's ZIP_CODE/ZIP5 are the OWNER's mailing ZIP (dropped); derive from a "
                "ZCTA/USPS polygon at the centroid"),
    "AssessTot": ("renamed", ["NET_VALUE"], "net taxable value = LAND_VAL + IMPRVT_VAL"),
    "AssessLand": ("renamed", ["LAND_VAL"], ""),
    "ExemptTot": ("missing", [], "the MOD-IV extract has no exemption amount (class 15* marks exempt property)"),
    "curmkttot": ("derived", ["NET_VALUE", "MUN"], "NET_VALUE / (Chapter 123 average ratio of the municipality "
                  "/ 100); ratios are not in the files (NJ Division of Taxation PDF)"),
    "curtaxclass": ("renamed", ["PROP_CLASS"], "MOD-IV property class (1, 2, 3A, 3B, 4A, 4B, 4C, 5A, 5B, 15A-F); "
                    "a different code system from NYC's 1-4"),
    "Latitude": ("derived", ["geometry", "centroid_lat"], "polygon centroid, EPSG:3424 -> EPSG:4326"),
    "Longitude": ("derived", ["geometry", "centroid_lon"], "polygon centroid, EPSG:3424 -> EPSG:4326"),
    "XCoord": ("derived", ["geometry", "centroid_x_ft"], "centroid in NJ State Plane EPSG:3424 ft (not NY 2263)"),
    "YCoord": ("derived", ["geometry", "centroid_y_ft"], "centroid in NJ State Plane EPSG:3424 ft (not NY 2263)"),
    "Shape_Area": ("derived", ["geometry", "area_sqft"], "polygon area, sq ft (MOD-IV CALC_ACRE is an alternative)"),
    "LandUse": ("derived", ["PROP_CLASS"], "PROP_CLASS -> one of our 11 codes (PROP_USE can refine exempt 15*)"),
    "BldgClass": ("renamed", ["BLDG_CLASS"], "MOD-IV building class: a numeric quality/design code, not PLUTO's A1-Z9"),
    "NumFloors": ("derived", ["BLDG_DESC"], "only by parsing the free-text BLDG_DESC (e.g. '2SF3UG' = 2-storey frame)"),
    "UnitsRes": ("renamed", ["DWELL"], "number of dwellings (COMM_DWELL = units in commercial buildings)"),
    "YearBuilt": ("renamed", ["YR_CONSTR"], "0 = unknown, as PLUTO"),
    "PropertyType": ("derived", ["PROP_CLASS"], "PROP_CLASS -> 11 labels (see the write-up's table)"),
    "PropertyTypeSource": ("derived", ["PROP_CLASS"], "would be a new value, e.g. 'propclass'"),
    "shape_type": ("derived", ["geometry"], ""),
    "bbox_xmin": ("derived", ["geometry"], ""),
    "bbox_ymin": ("derived", ["geometry"], ""),
    "bbox_xmax": ("derived", ["geometry"], ""),
    "bbox_ymax": ("derived", ["geometry"], ""),
    "num_parts": ("derived", ["geometry"], ""),
    "num_points": ("derived", ["geometry"], ""),
    "parts": ("derived", ["geometry"], "rings of the polygon, NJ State Plane ft"),
    "points": ("derived", ["geometry"], "rings of the polygon, NJ State Plane ft"),
}
# NJ fields with no primitive counterpart that could matter to the game.
GAME_USEFUL = {
    "SALE_PRICE": "last sale price (a real market price; $1/$0 = non-market transfer)",
    "DEED_DATE": "last sale/deed date, YYMMDD",
    "SALES_CODE": "sale validity code (blank/A = usable?)",
    "LAST_YR_TX": "last year's property tax bill, $",
    "BLDG_DESC": "building description (storeys, construction, garage)",
    "LAND_DESC": "lot dimensions / acreage text",
    "CALC_ACRE": "lot size in acres",
    "FAC_NAME": "facility name (schools, churches, businesses)",
    "PROP_USE": "exempt-property use code",
    "COMM_DWELL": "units in commercial buildings",
    "ADD_LOTS1": "additional lots billed with this one",
    "IMPRVT_VAL": "assessed building value (ours: AssessTot - AssessLand)",
    "QCODE": "qualifier: C#### = a condo unit",
}


def primitive_fields():
    sql = MIGRATION.read_text()
    body = re.search(r"CREATE TABLE properties \((.*?)\n\);", sql, re.S).group(1)
    fields = []
    for line in body.splitlines():
        m = re.match(r"\s*([A-Za-z_]\w*)\s+([A-Z]+)", line)
        if m:
            fields.append({"name": m.group(1), "type": m.group(2)})
    return fields


def filled(s, col):
    if col == "geometry":
        return s.notna() & ~s.is_empty
    if col == "dup_pin":
        return s.notna()
    t = s.astype("string").str.strip()
    ok = s.notna() & (t != "") & (t.str.lower() != "nan")
    if col in ZERO_IS_EMPTY:
        ok &= pd.to_numeric(s, errors="coerce").fillna(0) != 0
    return ok


def pct(mask):
    return round(100 * float(mask.mean()), 1) if len(mask) else None


def samples(s, col, n=3):
    if col in PERSONAL:
        return ["<redacted>"]
    vals = s[filled(s, col)].astype(str).drop_duplicates()
    return vals.sample(min(n, len(vals)), random_state=1).tolist() if len(vals) else []


def main():
    area_dir = sys.argv[1]
    df = pyogrio.read_dataframe(os.path.join(area_dir, "newark_area.gpkg"), layer="parcels")
    df = df.drop(columns=[c for c in df.columns if c in PERSONAL])
    counties = sorted(df.COUNTY_NAME.unique())
    groups = {c: df[df.COUNTY_NAME == c] for c in counties} | {"ALL": df}
    prim = primitive_fields()
    names = [f["name"] for f in prim]
    if set(names) != set(MAPPING):
        sys.exit(f"MAPPING out of date with {MIGRATION.name}: add {set(names) - set(MAPPING)}, "
                 f"remove {set(MAPPING) - set(names)}")

    def fill_by_group(col):
        return {g: pct(filled(d[col], col)) for g, d in groups.items()}

    overlap, missing = [], []
    for f in prim:
        kind, cols, how = MAPPING[f["name"]]
        src = [c for c in cols if c in df.columns]
        # Fill of a primitive field = rows where all of its NJ sources are filled.
        fill = {g: (pct(pd.concat([filled(d[c], c) for c in src], axis=1).all(axis=1)) if src else 0.0)
                for g, d in groups.items()}
        row = {"field": f["name"], "type": f["type"], "kind": kind, "nj_fields": cols, "how": how, "fill_pct": fill}
        if kind == "missing":
            missing.append(row | {"reason": "no NJ source"})
            continue
        overlap.append(row)
        low = {g: v for g, v in fill.items() if g != "ALL" and v < 50}
        if low:
            missing.append(row | {"reason": f"filled < 50% in {', '.join(f'{g} {v}%' for g, v in low.items())}"})

    used = {c for _, cols, _ in MAPPING.values() for c in cols}
    unique = []
    for col in df.columns:
        if col in used or col in CLIP_COLUMNS or col == "geometry":
            continue
        unique.append({"field": col, "dtype": str(df[col].dtype), "fill_pct": fill_by_group(col),
                       "samples": samples(df[col], col), "game_useful": GAME_USEFUL.get(col, "")})
    unique.sort(key=lambda u: (u["game_useful"] == "", u["field"]))

    nv = pd.to_numeric(df.NET_VALUE, errors="coerce")
    checks = {
        "parcels": {g: len(d) for g, d in groups.items()},
        "with_taxlist_row_pct": {g: pct(d.GIS_PIN.notna()) for g, d in groups.items()},
        "land_plus_improvement_eq_net_pct": pct((pd.to_numeric(df.LAND_VAL, errors="coerce")
                                                 + pd.to_numeric(df.IMPRVT_VAL, errors="coerce") == nv)[nv.notna()]),
        "duplicate_pin_rows": int(df.dup_pin.astype(bool).sum()),
        "condo_qualifier_rows": int(df.PAMS_PIN.str.contains(r"_C\d", regex=True).sum()),
        "prop_class_counts": df.PROP_CLASS.fillna("(no tax row)").value_counts().to_dict(),
    }
    out = {"source": area_dir, "primitive_from": str(MIGRATION.relative_to(REPO)), "groups": list(groups),
           "overlap": overlap, "missing": missing, "unique": unique, "checks": checks}
    ref = REPO / "ref"
    ref.mkdir(exist_ok=True)
    (ref / "nj-field-comparison.json").write_text(json.dumps(out, indent=2, default=str))
    (ref / "nj-field-comparison.md").write_text(report(out))
    print(f"overlap {len(overlap)}, missing {len(missing)}, unique {len(unique)} -> ref/nj-field-comparison.md/.json")


def report(o):
    g = o["groups"]
    head = "| " + " | ".join(g) + " |"
    fills = lambda f: " | ".join("" if f[x] is None else f"{f[x]:g}" for x in g)
    L = [f"# NJ Newark-area fields vs our parcel primitive", "",
         f"Generated by `parcelAPI/scripts/compare_nj_fields.py` from `{o['source']}`. Primitive fields: "
         f"`{o['primitive_from']}` (`CREATE TABLE properties`; the API's PropertyJSON is `SELECT *` of it). "
         "Fill = % of parcels with a non-blank value (0 counts as blank for year/sale/acre/dwelling/tax fields); "
         "for a field with several sources, all of them.", "",
         "Parcels: " + ", ".join(f"{k} {v:,}" for k, v in o["checks"]["parcels"].items()), "",
         "## 1. Overlap (primitive field ← NJ field)", "",
         f"| primitive | kind | NJ field(s) | how {head.replace('| ', '| fill % ', 1)}",
         "|" + "---|" * (4 + len(g))]
    for r in o["overlap"]:
        L.append(f"| {r['field']} | {r['kind']} | {', '.join(r['nj_fields'])} | {r['how']} | {fills(r['fill_pct'])} |")
    L += ["", "## 2. Missing", "", f"| primitive | reason | NJ field(s) | note {head.replace('| ', '| fill % ', 1)}",
          "|" + "---|" * (4 + len(g))]
    for r in o["missing"]:
        L.append(f"| {r['field']} | {r['reason']} | {', '.join(r['nj_fields']) or '-'} | {r['how']} | "
                 f"{fills(r['fill_pct'])} |")
    L += ["", "## 3. Unique to NJ (no primitive counterpart)", "",
          f"| NJ field | type | game use {head.replace('| ', '| fill % ', 1)} 3 samples |",
          "|" + "---|" * (4 + len(g))]
    for r in o["unique"]:
        s = "; ".join(f"`{v}`" for v in r["samples"])
        L.append(f"| {r['field']} | {r['dtype']} | {r['game_useful'] or '-'} | {fills(r['fill_pct'])} | {s} |")
    c = o["checks"]
    L += ["", "## Checks", "",
          "- Parcels with a MOD-IV row: " + ", ".join(f"{k} {v}%" for k, v in c["with_taxlist_row_pct"].items()),
          f"- LAND_VAL + IMPRVT_VAL = NET_VALUE on {c['land_plus_improvement_eq_net_pct']}% of rows with a value",
          f"- Parcel rows sharing a PAMS_PIN: {c['duplicate_pin_rows']}; rows with a condo qualifier (_C…): "
          f"{c['condo_qualifier_rows']}",
          "- PROP_CLASS: " + ", ".join(f"{k} {v:,}" for k, v in c["prop_class_counts"].items()), ""]
    return "\n".join(L)


if __name__ == "__main__":
    main()
