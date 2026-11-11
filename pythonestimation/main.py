"""Stream one valid parcel address from each of two remote parcel datasets and compare their
JSON structures (stdlib only).

Nothing is written to disk and neither archive is fully downloaded or unzipped: each remote zip
is opened through HTTP Range requests as if it were a local file, and only the bytes needed to
read the first few records are fetched.

Datasets:
  nyc  - NYC MapPLUTO (shapefile in a zip): .dbf attributes + .shp polygons, record by record
  wake - Wake County, NC parcels (one large GeoJSON in a zip): features parsed incrementally

Usage: python3 -I -B main.py

A parcel is VALID when its geometry is a polygon with at least one closed ring (>= 4 points)
and it has a street address that starts with a house number (e.g. "7712 BILL LOVE RD",
"174-11 67 AVENUE"). NYC records must also have a ZIP code and a latitude/longitude.
"""
import io
import json
import os
import re
import ssl
import struct
import subprocess
import sys
import zipfile
from urllib.request import Request, urlopen

NYC_URL = "https://s-media.nyc.gov/agencies/dcp/assets/files/zip/data-tools/bytes/mappluto/nyc_mappluto_26v2_shp.zip"
WAKE_URL = "https://assets-staging.govoutreach.com/test/wake-county-parcels.zip"

# --- NYC price data (not used yet; to assess next). MapPLUTO has no price; these join to it by
# BBL (borough + block + lot). Source: NYC Department of Finance (DOF).
#
# Official DOF ZIP / XLSX downloads. NOTE: nyc.gov currently answers 403 Forbidden to scripts
# (Python and curl alike), so these only download from a browser for now.
NYC_ASSESSMENT_ROLL_URL = "https://www.nyc.gov/assets/finance/downloads/tar/fy27_avroll1234.zip"  # FY27 final roll, all tax classes, 122.8 MB: market value per parcel
NYC_ROLLING_SALES_URLS = {  # actual sale prices, Nov 2025 - Oct 2026 (an .xlsx is itself a ZIP)
    "MN": "https://www.nyc.gov/assets/finance/downloads/pdf/rolling_sales/rollingsales_manhattan.xlsx",
    "BX": "https://www.nyc.gov/assets/finance/downloads/pdf/rolling_sales/rollingsales_bronx.xlsx",
    "BK": "https://www.nyc.gov/assets/finance/downloads/pdf/rolling_sales/rollingsales_brooklyn.xlsx",
    "QN": "https://www.nyc.gov/assets/finance/downloads/pdf/rolling_sales/rollingsales_queens.xlsx",
    "SI": "https://www.nyc.gov/assets/finance/downloads/pdf/rolling_sales/rollingsales_statenisland.xlsx",
}
# Same DOF data on NYC Open Data (reachable from scripts; queryable API / CSV, not ZIP).
NYC_OPEN_DATA_ASSESSMENT_URL = "https://data.cityofnewyork.us/resource/8y4t-faws.json"  # curmkttot / finmkttot = market value; boro + block + lot = BBL
NYC_OPEN_DATA_SALES_URL = "https://data.cityofnewyork.us/resource/w2pb-icbu.json"  # citywide annualized sales (recorded sale prices)



def ssl_context():
    """python.org macOS builds ship without CA certificates (until "Install Certificates.command"
    is run). Fall back to the macOS Keychain's root certificates, read in memory, so HTTPS stays
    verified instead of failing. (/etc/ssl/cert.pem is a last resort: it lacks newer roots such as
    GlobalSign Root R46, which data.cityofnewyork.us uses.)"""
    context = ssl.create_default_context()
    if context.get_ca_certs():
        return context
    if sys.platform == "darwin":
        roots = subprocess.run(
            ["security", "find-certificate", "-a", "-p", "/System/Library/Keychains/SystemRootCertificates.keychain"],
            capture_output=True, text=True,
        ).stdout
        if roots:
            context.load_verify_locations(cadata=roots)
            return context
    if os.path.exists("/etc/ssl/cert.pem"):
        context.load_verify_locations("/etc/ssl/cert.pem")
    return context


SSL_CONTEXT = ssl_context()

# House number (optionally hyphenated / lettered, e.g. "174-11", "12A") then a street name.
HOUSE_NUMBER_ADDRESS = re.compile(r"^\d+[A-Z]?(-\d+[A-Z]?)?\s+\S", re.IGNORECASE)

SHAPE_TYPES = {0: "Null", 5: "Polygon", 15: "PolygonZ", 25: "PolygonM", 31: "MultiPatch"}
POLYGON_SHAPES = {5, 15, 25}


class HttpRangeFile(io.RawIOBase):
    """Read-only, seekable file over HTTP. Fetches 1 MiB blocks on demand with Range requests and
    keeps them in memory, so zipfile can read a remote archive without downloading all of it."""

    BLOCK = 1 << 20

    def __init__(self, url):
        super().__init__()
        self.url, self.pos, self.blocks, self.bytes_fetched = url, 0, {}, 0
        with urlopen(Request(url, method="HEAD"), context=SSL_CONTEXT) as r:
            if r.headers.get("Accept-Ranges") != "bytes":
                raise RuntimeError(f"server does not support range requests: {url}")
            self.size = int(r.headers["Content-Length"])

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.pos

    def seek(self, offset, whence=io.SEEK_SET):
        base = {io.SEEK_SET: 0, io.SEEK_CUR: self.pos, io.SEEK_END: self.size}[whence]
        self.pos = max(0, base + offset)
        return self.pos

    def _block(self, index):
        if index not in self.blocks:
            start = index * self.BLOCK
            end = min(start + self.BLOCK, self.size) - 1
            with urlopen(Request(self.url, headers={"Range": f"bytes={start}-{end}"}), context=SSL_CONTEXT) as r:
                if r.status != 206:
                    raise RuntimeError(f"expected 206 Partial Content, got {r.status}")
                self.blocks[index] = r.read()
            self.bytes_fetched += len(self.blocks[index])
        return self.blocks[index]

    def read(self, n=-1):
        end = self.size if n is None or n < 0 else min(self.size, self.pos + n)
        out = bytearray()
        while self.pos < end:
            block = self._block(self.pos // self.BLOCK)
            offset = self.pos % self.BLOCK
            chunk = block[offset: offset + (end - self.pos)]
            out += chunk
            self.pos += len(chunk)
        return bytes(out)


# ---------------------------------------------------------------- NYC MapPLUTO (shapefile)

def dbf_records(stream, encoding):
    """Yield (deleted, attrs) for each .dbf record, reading the stream sequentially."""
    header = stream.read(32)
    n_records, header_len, record_len = struct.unpack("<IHH", header[4:12])
    descriptors = stream.read(header_len - 32)
    fields = []
    for i in range(0, len(descriptors), 32):
        if descriptors[i] == 0x0D:
            break
        name = descriptors[i:i + 11].split(b"\0")[0].decode("ascii")
        fields.append((name, chr(descriptors[i + 11]), descriptors[i + 16]))
    for _ in range(n_records):
        rec = stream.read(record_len)
        if len(rec) < record_len:
            return
        attrs, off = {}, 1
        for name, ftype, size in fields:
            raw = rec[off:off + size].decode(encoding, "replace").strip()
            off += size
            attrs[name] = dbf_value(raw, ftype)
        yield rec[0:1] == b"*", attrs


def dbf_value(raw, ftype):
    """Convert a .dbf field to a JSON-friendly value: numbers for N/F, null for empty."""
    if raw == "" or set(raw) <= {"*"}:
        return None
    if ftype in "NF":
        try:
            number = float(raw)
        except ValueError:
            return raw
        # .dbf stores whole numbers with decimals ("1000010101.00000"): keep those as ints
        return int(number) if number.is_integer() else number
    if ftype == "L":
        return raw.upper() in ("T", "Y")
    return raw


def shp_records(stream):
    """Yield a geometry summary for each .shp record (no need to unpack every vertex)."""
    stream.read(100)  # file header
    while True:
        rec_header = stream.read(8)
        if len(rec_header) < 8:
            return
        _, length_words = struct.unpack(">ii", rec_header)
        content = stream.read(length_words * 2)
        shape_type = struct.unpack("<i", content[:4])[0]
        if shape_type not in POLYGON_SHAPES:
            yield {"type": SHAPE_TYPES.get(shape_type, f"type {shape_type}"), "rings": 0, "points": 0}
            continue
        xmin, ymin, xmax, ymax = struct.unpack("<4d", content[4:36])
        n_parts, n_points = struct.unpack("<ii", content[36:44])
        yield {"type": SHAPE_TYPES[shape_type], "rings": n_parts, "points": n_points,
               "bbox": [xmin, ymin, xmax, ymax]}


def first_valid_nyc():
    """(blob, records scanned, remote file) for the first valid NYC parcel."""
    remote = HttpRangeFile(NYC_URL)
    with zipfile.ZipFile(remote) as z:
        names = z.namelist()
        base = next(n[:-4] for n in names if n.endswith(".shp"))
        encoding = z.read(base + ".cpg").decode().strip() if base + ".cpg" in names else "latin-1"
        projection = z.read(base + ".prj").decode() if base + ".prj" in names else None
        scanned = 0
        with z.open(base + ".shp") as shp, z.open(base + ".dbf") as dbf:
            for geometry, (deleted, attrs) in zip(shp_records(shp), dbf_records(dbf, encoding)):
                scanned += 1
                address = attrs.get("Address") or ""
                if (deleted or geometry["points"] < 4 or not HOUSE_NUMBER_ADDRESS.match(address)
                        or not attrs.get("ZipCode") or attrs.get("Latitude") is None):
                    continue
                geometry["crs"] = projection.split('"')[1] if projection else None
                return {"properties": attrs, "geometry": geometry}, scanned, remote
    return None, scanned, remote


# ---------------------------------------------------------------- Wake County (GeoJSON)

def geojson_features(text_stream, chunk_size=1 << 16):
    """Yield each feature of a GeoJSON FeatureCollection without loading the whole file."""
    decoder, buf = json.JSONDecoder(), ""
    while '"features"' not in buf:
        chunk = text_stream.read(chunk_size)
        if not chunk:
            raise ValueError("no \"features\" array found")
        buf += chunk
    pos = buf.index("[", buf.index('"features"')) + 1
    while True:
        while pos < len(buf) and buf[pos] in " \t\r\n,":
            pos += 1
        if pos < len(buf) and buf[pos] == "]":
            return
        try:
            feature, end = decoder.raw_decode(buf, pos)
        except json.JSONDecodeError:
            chunk = text_stream.read(chunk_size)
            if not chunk:
                raise
            buf, pos = buf[pos:] + chunk, 0
            continue
        yield feature
        buf, pos = buf[end:], 0


def polygon_summary(geometry):
    """Rings, points, bbox and approximate centre (bbox centre) of a GeoJSON (Multi)Polygon."""
    if not geometry or geometry.get("type") not in ("Polygon", "MultiPolygon"):
        return {"type": (geometry or {}).get("type"), "rings": 0, "points": 0}
    polygons = geometry["coordinates"] if geometry["type"] == "MultiPolygon" else [geometry["coordinates"]]
    rings = [ring for polygon in polygons for ring in polygon]
    xs = [pt[0] for ring in rings for pt in ring]
    ys = [pt[1] for ring in rings for pt in ring]
    return {"type": geometry["type"], "rings": len(rings), "points": len(xs),
            "bbox": [min(xs), min(ys), max(xs), max(ys)] if xs else None,
            "center": [(min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2] if xs else None,
            "crs": "lon/lat (GeoJSON)"}


def first_valid_wake():
    """(blob, records scanned, remote file) for the first valid Wake County parcel."""
    remote = HttpRangeFile(WAKE_URL)
    with zipfile.ZipFile(remote) as z:
        member = next(n for n in z.namelist() if n.endswith(".geojson") or n.endswith(".json"))
        scanned = 0
        with z.open(member) as raw:
            for feature in geojson_features(io.TextIOWrapper(raw, encoding="utf-8")):
                scanned += 1
                props = feature.get("properties") or {}
                geometry = polygon_summary(feature.get("geometry"))
                if geometry["points"] < 4 or not HOUSE_NUMBER_ADDRESS.match(props.get("SITE_ADDRESS") or ""):
                    continue
                return {"properties": props, "geometry": geometry}, scanned, remote
    return None, scanned, remote


# ---------------------------------------------------------------- structure comparison

# Same concept, different field name in each dataset ("-" = not available there).
CONCEPTS = [
    ("parcel id", "BBL", "PIN_NUM"),
    ("full address", "Address", "SITE_ADDRESS"),
    ("house number", "-", "STNUM"),
    ("street name", "-", "FULL_STREET_NAME"),
    ("zip code", "ZipCode", "ZIPNUM"),
    ("city / borough", "Borough", "CITY_DECODE"),
    ("latitude", "Latitude", "- (geometry centre)"),
    ("longitude", "Longitude", "- (geometry centre)"),
    ("total assessed value", "AssessTot", "TOTAL_VALUE_ASSD"),
    ("land value", "AssessLand", "LAND_VAL"),
    ("building value", "-", "BLDG_VAL"),
    ("last sale price", "-", "TOTSALPRICE"),
    ("year built", "YearBuilt", "YEAR_BUILT"),
    ("land use", "LandUse", "TYPE_USE_DECODE"),
    ("building area", "BldgArea", "HEATEDAREA"),
    ("lot area", "LotArea (sq ft)", "DEED_ACRES (acres)"),
    ("units", "UnitsTotal", "TOTUNITS"),
    ("buildings", "NumBldgs", "TOTSTRUCTS"),
    ("owner name", "OwnerName", "-"),
]


def json_type(value):
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "boolean"
    if isinstance(value, (int, float)):
        return "number"
    if isinstance(value, str):
        return "string"
    return "array" if isinstance(value, list) else type(value).__name__


def normalize(key):
    return re.sub(r"[^a-z0-9]", "", key.lower())


def short(value, width=44):
    text = json.dumps(value) if value is None or isinstance(value, (bool, list, dict)) else str(value)
    return text if len(text) <= width else text[: width - 1] + "…"


def print_keys(title, mapping):
    """One aligned block: key, JSON type, example value."""
    print(f"  {title} ({len(mapping)} keys)")
    width = max(map(len, mapping))
    for key, value in mapping.items():
        print(f"    {key:<{width}}  {json_type(value):<7}  {short(value)}")


def print_dataset(label, address_key, blob, scanned, remote):
    print(f"\n{label}  -  example: {blob['properties'][address_key]}")
    print(f"  (first valid of {scanned} records scanned; fetched {remote.bytes_fetched / 1e6:.1f} MB "
          f"of {remote.size / 1e6:.1f} MB, in memory)\n")
    print_keys("geometry", blob["geometry"])
    print()
    print_keys("properties", blob["properties"])


def print_comparison(nyc, wake):
    print("\nSAME CONCEPT, DIFFERENT KEY")
    print(f"  {'concept':<22}{'nyc key':<18}wake key")
    for concept, nyc_key, wake_key in CONCEPTS:
        print(f"  {concept:<22}{nyc_key:<18}{wake_key}")
    shared = sorted(set(map(normalize, nyc["properties"])) & set(map(normalize, wake["properties"])))
    print(f"\n  same key name in both (ignoring case/underscores): {', '.join(shared) or 'none'}")


def main():
    nyc, nyc_scanned, nyc_remote = first_valid_nyc()
    wake, wake_scanned, wake_remote = first_valid_wake()
    if nyc:
        print_dataset("NYC MAPPLUTO (shapefile)", "Address", nyc, nyc_scanned, nyc_remote)
    if wake:
        print_dataset("WAKE COUNTY PARCELS (GeoJSON)", "SITE_ADDRESS", wake, wake_scanned, wake_remote)
    if nyc and wake:
        print_comparison(nyc, wake)


if __name__ == "__main__":
    main()
