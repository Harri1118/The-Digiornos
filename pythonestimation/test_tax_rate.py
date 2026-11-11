"""Test the assessment rate r against the roll's tax class (curtaxclass).

For each sampled address with a market value, checks that
    curacttot (assessed) == curmkttot (market) * r,   r = 0.06 for tax class 1*, else 0.45.
Downloads a sample of the FY2027 roll into memory only (nothing is written to disk).
Run: python3 test_tax_rate.py [rows]   (default 50000)
"""
import csv
import io
import sys
import urllib.parse
import urllib.request
from collections import Counter, defaultdict

from main import SSL_CONTEXT

ROLL = "https://data.cityofnewyork.us/resource/8y4t-faws.csv"
FIELDS = "parid,housenum_lo,street_name,zip_code,curmkttot,curacttot,curtaxclass"


def rate(tax_class: str):
    if not tax_class:
        return None
    return 0.06 if tax_class.startswith("1") else 0.45


def main():
    rows = int(sys.argv[1]) if len(sys.argv) > 1 else 50_000
    query = urllib.parse.urlencode({"$select": FIELDS, "$where": "year='2027' AND period=3", "$limit": rows})
    print(f"Downloading {rows:,} roll rows into memory...")
    with urllib.request.urlopen(f"{ROLL}?{query}", context=SSL_CONTEXT, timeout=600) as response:
        text = response.read().decode("utf-8")

    seen = Counter()          # class -> rows
    priced = Counter()        # class -> rows with an address and a market value > 0
    matched = Counter()       # class -> rows where assessed == market * r
    ratios = defaultdict(Counter)
    mismatches = []
    no_class = 0
    for row in csv.DictReader(io.StringIO(text)):
        tax_class = row["curtaxclass"].strip()
        seen[tax_class or "(empty)"] += 1
        if not tax_class:
            no_class += 1
            continue
        address = f"{row['housenum_lo']} {row['street_name']}".strip()
        market, assessed = float(row["curmkttot"] or 0), float(row["curacttot"] or 0)
        if not address or market <= 0:
            continue
        priced[tax_class] += 1
        r = rate(tax_class)
        ratios[tax_class][round(assessed / market, 3)] += 1
        if abs(assessed - market * r) <= max(1, assessed * 0.001):  # allow rounding of large values
            matched[tax_class] += 1
        elif len(mismatches) < 10:
            mismatches.append(f"  {row['parid']}  {address}  class {tax_class}: {assessed:,.0f} / {market:,.0f} = {assessed / market:.4f} (r = {r})")

    total = sum(seen.values())
    print(f"\n{total:,} rows; curtaxclass present on {total - no_class:,} ({100 * (total - no_class) / total:.2f}%)\n")
    print(f"{'class':<7}{'r':>6}{'rows':>9}{'priced':>9}{'match r':>9}{'match %':>9}   assessed/market ratios seen")
    for tax_class in sorted(seen):
        r = rate(tax_class if tax_class != "(empty)" else "")
        n = priced[tax_class]
        pct = f"{100 * matched[tax_class] / n:.2f}" if n else "-"
        common = ", ".join(f"{k} x{v}" for k, v in ratios[tax_class].most_common(3))
        print(f"{tax_class:<7}{r if r is not None else '-':>6}{seen[tax_class]:>9,}{n:>9,}{matched[tax_class]:>9,}{pct:>9}   {common}")
    all_priced, all_matched = sum(priced.values()), sum(matched.values())
    print(f"\nOverall: {all_matched:,} / {all_priced:,} priced addresses match r ({100 * all_matched / max(all_priced, 1):.2f}%)")
    if mismatches:
        print("Mismatches (first 10):")
        print("\n".join(mismatches))


if __name__ == "__main__":
    main()
