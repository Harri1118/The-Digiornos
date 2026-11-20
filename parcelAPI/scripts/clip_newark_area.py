"""Clip NJGIN "Parcels and MOD-IV" county files to a circle around a point (default: downtown Newark).

Research tool, not part of the parcel API build. Reads the per-county zips downloaded from NJOGIS
(https://geoapps.nj.gov/njgin/parcel/parcels_shp_dbf_<County>.zip), each in its own directory:
    <nj_dir>/<county>/parcels_shp_dbf_<County>.zip   (holds <County>CountyParcels.shp + <County>TaxList.dbf)

The zips are untrusted data: they are read in place through GDAL's /vsizip/ (pyogrio parses data only,
nothing is unpacked or executed). Keep this script outside the data directories.

Setup (a venv outside the repo, nothing global):
    python3 -m venv /tmp/nj-venv && /tmp/nj-venv/bin/pip install pyogrio geopandas shapely pyproj matplotlib
Run from the repo root:
    /tmp/nj-venv/bin/python3 -I parcelAPI/scripts/clip_newark_area.py \
        --radius-km 10 --lat 40.7357 --lon -74.1724 [--map /tmp/nj-area/newark-area-map.png] parcelAPI/data/nj

A parcel is kept when its polygon centroid, computed in NAD83 / New Jersey State Plane (EPSG:3424,
US survey feet, the files' own CRS), lies within the radius of the centre. Each parcel gets its MOD-IV
tax-list row joined by PAMS_PIN = GIS_PIN. Owner names (already redacted by the State) and the owner's
mailing address are dropped from every output.

Writes to <nj_dir>/newark-area/:
    newark_area.gpkg                 parcels (EPSG:3424 polygons) + attributes, layer "parcels"
    newark_area_attributes.csv       the same attributes without geometry
    counts_by_municipality.csv       parcels per municipality (+ the whole municipality's tax-list rows with no
                                     polygon, e.g. condo units)
    counts_by_county.csv             parcels per county (0 = the county contributes nothing)
"""
import argparse
import glob
import os
import sys

import geopandas as gpd
import pandas as pd
import pyogrio
from pyproj import Transformer

NJ_CRS = "EPSG:3424"  # NAD83 / New Jersey (ftUS); the .prj is this plus a vertical datum
FT_PER_M = 1 / 0.3048006096012192
# Owner name + owner mailing address (ZIP_CODE/ZIP5/ZIP_PLUS4 are the mailing ZIP, not the parcel's).
PERSONAL = ["OWNER_NAME", "ST_ADDRESS", "CITY_STATE", "ZIP_CODE", "ZIP5", "ZIP_PLUS4"]


def read_county(zip_path):
    county = os.path.basename(zip_path)[len("parcels_shp_dbf_"):-len(".zip")]
    base = f"/vsizip/{zip_path}"
    parcels = pyogrio.read_dataframe(f"{base}/{county}CountyParcels.shp")
    if "New Jersey (ftUS)" not in parcels.crs.to_wkt():
        sys.exit(f"{zip_path}: unexpected CRS {parcels.crs.name}")
    parcels = parcels.set_crs(NJ_CRS, allow_override=True)
    # BLOCK/LOT are dropped at the join: the parcel layer has the same values.
    tax = pyogrio.read_dataframe(f"{base}/{county}TaxList.dbf").drop(columns=PERSONAL, errors="ignore")
    return county, parcels, tax


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("nj_dir")
    ap.add_argument("--radius-km", type=float, default=10)
    ap.add_argument("--lat", type=float, default=40.7357)
    ap.add_argument("--lon", type=float, default=-74.1724)
    ap.add_argument("--map", help="optional PNG path for a map of the clipped parcels")
    a = ap.parse_args()

    cx, cy = Transformer.from_crs("EPSG:4326", NJ_CRS, always_xy=True).transform(a.lon, a.lat)
    radius_ft = a.radius_km * 1000 * FT_PER_M
    out_dir = os.path.join(a.nj_dir, "newark-area")
    os.makedirs(out_dir, exist_ok=True)

    kept, by_county, by_muni = [], [], []
    for zip_path in sorted(glob.glob(os.path.join(a.nj_dir, "*", "parcels_shp_dbf_*.zip"))):
        county, parcels, tax = read_county(zip_path)
        cent = parcels.geometry.centroid
        inside = parcels[((cent.x - cx) ** 2 + (cent.y - cy) ** 2) ** 0.5 <= radius_ft].copy()
        c = cent[inside.index]
        inside["centroid_x_ft"], inside["centroid_y_ft"] = c.x.round(1), c.y.round(1)
        ll = gpd.GeoSeries(c, crs=NJ_CRS).to_crs("EPSG:4326")
        inside["centroid_lat"], inside["centroid_lon"] = ll.y.round(6), ll.x.round(6)
        inside["dist_km"] = (((c.x - cx) ** 2 + (c.y - cy) ** 2) ** 0.5 / FT_PER_M / 1000).round(3)
        inside["area_sqft"] = inside.geometry.area.round(1)
        inside["dup_pin"] = inside.PAMS_PIN.duplicated(keep=False)
        inside["COUNTY_NAME"] = county
        # Municipality from the PIN's first 4 digits: the parcel layer's own MUN is blank or wrong on a few
        # rows (e.g. 2004_191_18, an Elizabeth lot, carries MUN 2005 = Fanwood).
        inside["MUN"] = inside.PAMS_PIN.str[:4]
        names = tax.groupby("CD_CODE").MUN_NAME.agg(lambda s: s.mode().iat[0] if s.notna().any() else None)
        inside["MUN_NAME_"] = inside.MUN.map(names)
        joined = inside.merge(tax.drop(columns=["MUN_NAME", "BLOCK", "LOT"]), how="left", left_on="PAMS_PIN", right_on="GIS_PIN")
        joined = joined.rename(columns={"MUN_NAME_": "MUN_NAME"})
        kept.append(joined)
        by_county.append({"county": county, "parcels_in_area": len(inside),
                          "county_parcels": len(parcels), "with_taxlist_row": int(joined.GIS_PIN.notna().sum())})
        no_poly = tax[~tax.GIS_PIN.isin(set(parcels.PAMS_PIN))].groupby("CD_CODE").size()
        for mun, n in inside.groupby("MUN").size().items():
            by_muni.append({"county": county, "mun_code": mun, "municipality": names.get(mun), "parcels": n,
                            "muni_taxlist_rows_without_polygon": int(no_poly.get(mun, 0))})
        print(f"{county}: {len(inside):,} of {len(parcels):,} parcels inside", flush=True)

    area = gpd.GeoDataFrame(pd.concat(kept, ignore_index=True), geometry="geometry", crs=NJ_CRS)
    for col in area.columns:  # LASTUPDATE: write dates as ISO text in both outputs
        if str(area[col].dtype).startswith("datetime"):
            area[col] = area[col].dt.strftime("%Y-%m-%d")
    gpkg = os.path.join(out_dir, "newark_area.gpkg")
    if os.path.exists(gpkg):
        os.remove(gpkg)
    pyogrio.write_dataframe(area, gpkg, layer="parcels", driver="GPKG")
    area.drop(columns="geometry").to_csv(os.path.join(out_dir, "newark_area_attributes.csv"), index=False)
    muni = pd.DataFrame(by_muni).sort_values("parcels", ascending=False)
    muni.to_csv(os.path.join(out_dir, "counts_by_municipality.csv"), index=False)
    county = pd.DataFrame(by_county)
    county.to_csv(os.path.join(out_dir, "counts_by_county.csv"), index=False)

    print(f"\ncentre {a.lat}, {a.lon}; radius {a.radius_km} km; centroids in {NJ_CRS}")
    print(county.to_string(index=False))
    print()
    print(muni.to_string(index=False))
    print(f"\ntotal {len(area):,} parcels -> {out_dir}")

    if a.map:
        draw_map(area, muni, cx, cy, radius_ft, a)


def draw_map(area, muni, cx, cy, radius_ft, a):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.patches import Circle

    os.makedirs(os.path.dirname(os.path.abspath(a.map)), exist_ok=True)
    fig, ax = plt.subplots(figsize=(11, 9), dpi=110)
    colors = list(plt.get_cmap("tab20").colors) + list(plt.get_cmap("tab20b").colors)
    order = muni.sort_values("municipality").reset_index(drop=True)
    for i, r in order.iterrows():
        pts = area[(area.MUN == r.mun_code) & (area.COUNTY_NAME == r.county)]
        name = (r.municipality or r.mun_code).title()
        ax.scatter(pts.centroid_x_ft, pts.centroid_y_ft, s=0.3, color=colors[i % len(colors)],
                   label=f"{name} ({r.county}) {r.parcels:,}", rasterized=True)
        if r.parcels >= 1000:
            ax.annotate(name, (pts.centroid_x_ft.median(), pts.centroid_y_ft.median()), fontsize=7, ha="center",
                        bbox=dict(boxstyle="round,pad=0.15", fc="white", ec="none", alpha=0.75))
    ax.add_patch(Circle((cx, cy), radius_ft, fill=False, color="black", lw=1.2))
    ax.plot(cx, cy, "k+", ms=12)
    ax.set_aspect("equal")
    ax.set_xticks([]), ax.set_yticks([])
    ax.set_title(f"Parcels within {a.radius_km:g} km of ({a.lat}, {a.lon}): {len(area):,} parcels, "
                 f"{len(order)} municipalities")
    ax.legend(loc="center left", bbox_to_anchor=(1.01, 0.5), fontsize=7, markerscale=12, frameon=False)
    fig.savefig(a.map, bbox_inches="tight")
    print(f"map -> {a.map}")


if __name__ == "__main__":
    main()
