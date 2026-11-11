"""Cross-check NYC parcels (MapPLUTO) against NYC financial data (FY2027 DOF assessment roll):
do the parcel IDs (BBL) map between them, and do the addresses agree?

Both sources are decompressed in full, in memory; nothing is written to disk.
  - MapPLUTO zip (main.NYC_URL): every parcel's BBL, address and ZIP code.
  - FY2027 final assessment roll, all tax classes. The official ZIP (main.NYC_ASSESSMENT_ROLL_URL)
    answers 403 Forbidden to scripts, so the identical roll is read from NYC Open Data
    (main.NYC_OPEN_DATA_ASSESSMENT_URL), one request per borough, in parallel.

Usage: python3 -I -B compare_nyc_ids.py
"""
import csv
import io
import os
import re
import struct
import sys
import time
import urllib.parse
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # -I leaves the script's folder off sys.path
from main import NYC_OPEN_DATA_ASSESSMENT_URL, NYC_URL, SSL_CONTEXT  # noqa: E402

BOROUGHS = {"1": "Manhattan", "2": "Bronx", "3": "Brooklyn", "4": "Queens", "5": "Staten Island"}
ROLL_YEAR = "2027"
ROW_LIMIT = 3_000_000  # per borough request; well above the largest borough

# Street-name normalisation so "WEST 38TH STREET" and "W 38 ST" compare equal.
STREET_WORDS = {
    "STREET": "ST", "AVENUE": "AVE", "ROAD": "RD", "PLACE": "PL", "BOULEVARD": "BLVD", "DRIVE": "DR",
    "LANE": "LN", "COURT": "CT", "TERRACE": "TER", "PARKWAY": "PKWY", "HIGHWAY": "HWY",
    "EXPRESSWAY": "EXPY", "SQUARE": "SQ", "PLAZA": "PLZ", "CIRCLE": "CIR", "TURNPIKE": "TPKE",
    "NORTH": "N", "SOUTH": "S", "EAST": "E", "WEST": "W", "SAINT": "ST",
}
ORDINAL = re.compile(r"\b(\d+)(ST|ND|RD|TH)\b")
HOUSE_NUMBER = re.compile(r"^(\d+[A-Z]?(?:-\d+[A-Z]?)?)\s+(.+)$")


def log(message):
    print(message, file=sys.stderr, flush=True)


def fetch(url, timeout=900):
    with urllib.request.urlopen(url, context=SSL_CONTEXT, timeout=timeout) as response:
        return response.read()


# ---------------------------------------------------------------- MapPLUTO (full decompression)

def load_pluto():
    """BBL -> (address, zip) for every MapPLUTO parcel, from the fully decompressed .dbf."""
    started = time.time()
    archive = fetch(NYC_URL)
    log(f"  MapPLUTO zip downloaded into memory: {len(archive) / 1e6:.1f} MB ({time.time() - started:.0f}s)")
    with zipfile.ZipFile(io.BytesIO(archive)) as z:
        dbf_name = next(n for n in z.namelist() if n.endswith(".dbf"))
        cpg_name = dbf_name[:-4] + ".cpg"
        encoding = z.read(cpg_name).decode().strip() if cpg_name in z.namelist() else "latin-1"
        dbf_size = z.getinfo(dbf_name).file_size
        with z.open(dbf_name) as dbf:
            header = dbf.read(32)
            n_records, header_len, record_len = struct.unpack("<IHH", header[4:12])
            descriptors = dbf.read(header_len - 32)
            offsets, off = {}, 1
            for i in range(0, len(descriptors), 32):
                if descriptors[i] == 0x0D:
                    break
                name = descriptors[i:i + 11].split(b"\0")[0].decode("ascii")
                size = descriptors[i + 16]
                offsets[name] = (off, off + size)
                off += size
            (bbl_a, bbl_b), (adr_a, adr_b), (zip_a, zip_b) = offsets["BBL"], offsets["Address"], offsets["ZipCode"]
            parcels, batch = {}, 4096
            for start in range(0, n_records, batch):
                block = dbf.read(record_len * min(batch, n_records - start))
                for pos in range(0, len(block), record_len):
                    if block[pos:pos + 1] == b"*":  # deleted record
                        continue
                    # BBL is a float field written in scientific notation ("1.00001010000e+09"),
                    # so parse it as a number; truncating at "." would leave only the borough digit.
                    raw_bbl = block[pos + bbl_a: pos + bbl_b].decode("ascii").strip()
                    if not raw_bbl:
                        continue
                    bbl = f"{int(float(raw_bbl)):010d}"
                    address = block[pos + adr_a: pos + adr_b].decode(encoding, "replace").strip()
                    raw_zip = block[pos + zip_a: pos + zip_b].decode("ascii").strip()
                    zip_code = str(int(float(raw_zip))) if raw_zip else ""
                    parcels[bbl] = (address, zip_code if zip_code != "0" else "")
    log(f"  MapPLUTO decompressed: {dbf_size / 1e6:.0f} MB .dbf, {len(parcels):,} parcels ({time.time() - started:.0f}s)")
    return parcels, len(archive), dbf_size


# ---------------------------------------------------------------- assessment roll (Open Data)

def fetch_roll_borough(boro):
    query = urllib.parse.urlencode({
        "$select": "parid,easement,housenum_lo,housenum_hi,street_name,zip_code",
        "$where": f"year='{ROLL_YEAR}' AND boro={boro}",
        "$limit": ROW_LIMIT,
    })
    started = time.time()
    body = fetch(NYC_OPEN_DATA_ASSESSMENT_URL.replace(".json", ".csv") + "?" + query)
    rows = list(csv.reader(io.StringIO(body.decode("utf-8"))))[1:]  # drop the header row
    if len(rows) >= ROW_LIMIT:
        raise RuntimeError(f"borough {boro}: hit the {ROW_LIMIT:,}-row limit; results would be truncated")
    log(f"  roll {BOROUGHS[boro]}: {len(rows):,} rows, {len(body) / 1e6:.1f} MB ({time.time() - started:.0f}s)")
    return boro, rows, len(body)


# ---------------------------------------------------------------- comparison helpers

def normalize_street(street):
    words = re.sub(r"[^A-Z0-9 ]", " ", street.upper()).split()
    return " ".join(ORDINAL.sub(r"\1", STREET_WORDS.get(word, word)) for word in words)


def house_number_matches(number, lo, hi):
    if number in (lo, hi):
        return True
    if number.isdigit() and lo.isdigit() and hi.isdigit():  # inside the roll's house-number range
        return int(lo) <= int(number) <= int(hi)
    return False


def pct(part, whole):
    return f"{part / whole:6.1%}" if whole else "     -"


def lot_kind(bbl):
    """Rough category of a tax lot from its 4-digit lot number."""
    lot = int(bbl[6:10])
    if 1001 <= lot <= 6999:
        return "condo unit lots (lot 1001-6999)"
    if 7501 <= lot <= 7599:
        return "condo billing lots (lot 7501-7599)"
    if lot >= 8000:
        return "lot 8000+ (e.g. utility / special lots)"
    return "regular lots"


# ---------------------------------------------------------------- main

def main():
    started = time.time()
    log("Loading (in memory, nothing written to disk)...")
    with ThreadPoolExecutor(max_workers=5) as pool:
        roll_jobs = [pool.submit(fetch_roll_borough, boro) for boro in BOROUGHS]  # run while MapPLUTO loads
        pluto, pluto_zip_size, pluto_dbf_size = load_pluto()
        roll_results = [job.result() for job in roll_jobs]

    # Roll: one entry per BBL. Prefer the base record (no easement) for address comparison.
    roll_rows, roll_bytes, roll = 0, 0, {}
    easement_rows = 0
    for _, rows, size in roll_results:
        roll_bytes += size
        for parid, easement, lo, hi, street, zip_code in rows:
            roll_rows += 1
            bbl = parid[:10]
            if easement.strip() or len(parid) > 10:
                easement_rows += 1
                roll.setdefault(bbl, (lo.strip(), hi.strip(), street.strip(), zip_code.strip()))
            else:
                roll[bbl] = (lo.strip(), hi.strip(), street.strip(), zip_code.strip())

    pluto_ids, roll_ids = set(pluto), set(roll)
    both = pluto_ids & roll_ids
    only_pluto, only_roll = pluto_ids - roll_ids, roll_ids - pluto_ids

    print("NYC PARCEL ID + ADDRESS CROSS-CHECK  (MapPLUTO 26v2  vs  FY2027 DOF assessment roll)\n")
    print("SOURCES (fully decompressed in memory)")
    print(f"  MapPLUTO             {len(pluto):>10,} parcels   (zip {pluto_zip_size / 1e6:.1f} MB -> .dbf {pluto_dbf_size / 1e6:,.0f} MB)")
    print(f"  Assessment roll      {roll_rows:>10,} records   {len(roll_ids):,} unique BBLs, {easement_rows:,} easement records "
          f"(Open Data CSV {roll_bytes / 1e6:.0f} MB)")

    print("\nID MAPPING (BBL = borough + block + lot)")
    print(f"  MapPLUTO parcels found in the roll     {pct(len(both), len(pluto_ids))}   ({len(both):,} of {len(pluto_ids):,})")
    print(f"  roll BBLs found in MapPLUTO           {pct(len(both), len(roll_ids))}   ({len(both):,} of {len(roll_ids):,})")
    print("\n  MapPLUTO -> roll, by borough")
    for code, name in BOROUGHS.items():
        ids = [b for b in pluto_ids if b[0] == code]
        hit = sum(1 for b in ids if b in roll_ids)
        print(f"    {name:<15} {pct(hit, len(ids))}   ({hit:,} of {len(ids):,})")
    for title, missing, base in (("roll BBLs missing from MapPLUTO", only_roll, len(roll_ids)),
                                 ("MapPLUTO parcels missing from the roll", only_pluto, len(pluto_ids))):
        kinds = {}
        for bbl in missing:
            kinds[lot_kind(bbl)] = kinds.get(lot_kind(bbl), 0) + 1
        print(f"\n  {title}: {len(missing):,} ({pct(len(missing), base).strip()} of {base:,}), by lot type")
        for kind, count in sorted(kinds.items(), key=lambda kv: -kv[1]):
            print(f"    {kind:<42} {count:>9,}   {pct(count, len(missing))}")

    # Address comparison on parcels present in both.
    have_both = exact = full_norm = house = street_exact = street_norm = zips = zips_both = 0
    mismatches = []
    for bbl in both:
        address, pluto_zip = pluto[bbl]
        lo, hi, street, roll_zip = roll[bbl]
        if pluto_zip and roll_zip:
            zips_both += 1
            zips += pluto_zip == roll_zip.split("-")[0]
        parsed = HOUSE_NUMBER.match(address.upper())
        if not parsed or not street:
            continue
        have_both += 1
        number, pluto_street = parsed.groups()
        roll_address = f"{lo} {street}".strip()
        exact += " ".join(address.upper().split()) == " ".join(roll_address.upper().split())
        same_house = house_number_matches(number, lo, hi)
        same_street = normalize_street(pluto_street) == normalize_street(street)
        house += same_house
        street_exact += " ".join(pluto_street.split()) == " ".join(street.upper().split())
        street_norm += same_street
        full_norm += same_house and same_street
        if not same_street and len(mismatches) < 8:
            mismatches.append((bbl, address, roll_address))

    print(f"\nADDRESS MATCH (on the {len(both):,} parcels in both)")
    print(f"  both have a house number + street      {pct(have_both, len(both))}   ({have_both:,})")
    print(f"  ...of those:")
    print(f"    identical address text               {pct(exact, have_both)}")
    print(f"    same house number (or within range)  {pct(house, have_both)}")
    print(f"    same street, exact text              {pct(street_exact, have_both)}")
    print(f"    same street, normalized              {pct(street_norm, have_both)}   (ST/STREET, 38TH/38, W/WEST ...)")
    print(f"    same full address, normalized        {pct(full_norm, have_both)}")
    print(f"  same ZIP code (where both have one)    {pct(zips, zips_both)}   ({zips_both:,} with both)")

    # Independent of BBL: do the same addresses / street names exist in both, per borough?
    roll_streets, roll_addresses = set(), {}
    for bbl, (lo, hi, street, _) in roll.items():
        if not street:
            continue
        name = normalize_street(street)
        roll_streets.add((bbl[0], name))
        for number in {lo, hi} - {""}:
            roll_addresses.setdefault((bbl[0], number, name), bbl)
    pluto_streets, addr_total, addr_found, addr_same_bbl = set(), 0, 0, 0
    for bbl, (address, _) in pluto.items():
        parsed = HOUSE_NUMBER.match(address.upper())
        if not parsed:
            continue
        number, street = parsed.groups()
        name = normalize_street(street)
        pluto_streets.add((bbl[0], name))
        addr_total += 1
        match = roll_addresses.get((bbl[0], number, name))
        if match:
            addr_found += 1
            addr_same_bbl += match == bbl
    common_streets = pluto_streets & roll_streets
    print("\nMATCH BY STREET NAME / ADDRESS (ignoring IDs; regex-normalized, within the same borough)")
    print(f"  MapPLUTO street names found in roll    {pct(len(common_streets), len(pluto_streets))}   "
          f"({len(common_streets):,} of {len(pluto_streets):,} borough+street names)")
    print(f"  roll street names found in MapPLUTO   {pct(len(common_streets), len(roll_streets))}   "
          f"({len(common_streets):,} of {len(roll_streets):,})")
    print(f"  MapPLUTO addresses found in roll       {pct(addr_found, addr_total)}   "
          f"({addr_found:,} of {addr_total:,} parcels with house number + street)")
    print(f"  ...and the roll gives the same BBL     {pct(addr_same_bbl, addr_found)}")

    print("\nEXAMPLES WHERE THE STREET DIFFERS (BBL: MapPLUTO | roll)")
    for bbl, a, b in mismatches:
        print(f"  {bbl}: {a:<34} | {b}")
    log(f"\nDone in {time.time() - started:.0f}s.")


if __name__ == "__main__":
    main()
