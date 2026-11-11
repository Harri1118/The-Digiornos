// Is a parcel a real, mappable place? Used by the importer (invalid parcels are never inserted) and by the
// API (a pick that somehow fails is replaced). Ported from the address categorizer in
// code-challenge-addresses (categorizeAddress.ts), cut down to NYC parcel addresses, which are only
// "<house number> <street>" ("148-34 58 AVENUE", "560 SENECA AVENUE"), never a city, state or ZIP.
//
// Valid: a house number and a street name, or a PO box. Everything else is invalid: blank, gibberish,
// a street with no house number ("BROADWAY", "38 STREET" = 38th Street), an intersection ("X AND Y"),
// or a relative location ("7 MILES SW OF ..."). A parcel also needs coordinates, to be put on the map.
// The ZIP code and format details (units, hyphens, ...) never make a parcel invalid.

export type ParcelProblem =
  | "empty"            // blank
  | "gibberish"        // no letters at all ("145", "-")
  | "intersection"     // "X AND Y", "X & Y", "X @ Y"
  | "relative-location" // "7 MILES SW OF STERLING"
  | "no-house-number"  // a street alone: "BROADWAY", "EAST 4 STREET", "38 STREET", "3RD PLACE", "PIER 9"
  | "no-street-name"   // a house number with no street: "12A 5"
  | "no-coordinates";  // no Latitude / Longitude

export const PARCEL_PROBLEMS: ParcelProblem[] = [
  "empty", "gibberish", "intersection", "relative-location", "no-house-number", "no-street-name", "no-coordinates",
];

const PO_BOX = /\b(?:P\.?\s*O\.?\s*BOX|POST\s+OFFICE\s+BOX)\b/;
const INTERSECTION = /\s(?:&|AND|@)\s/;
const RELATIVE_LOCATION = /\b\d+(?:\.\d+)?\s*(?:MI|MILES?|FEET|FT|YDS?|YARDS?)\.?\s.*\bOF\b/;
// One house number: "560", "94A", "312-A", "N123" (letter-prefixed grid style), then optional more numbers
// joined by "-", "/" or "&": Queens "148-34", ranges "3485-3489", "194/200", "41-26&24", "6 -05".
// A letter suffix is one letter, so "3RD PLACE" and "785EAST 34 STREET" are not house numbers.
const NUMBER = String.raw`[NSEW]?\d+(?:-?[A-Z])?`;
const HOUSE_NUMBER = new RegExp(String.raw`^${NUMBER}(?:\s?[-/&]+\s?${NUMBER})*(?:\s+1/2)?(?=\s)`);
// Street-type words that aren't a street name by themselves: "38 STREET" is 38th Street with no house number.
const STREET_TYPE_ONLY = /^(?:STREET|ST|AVENUE|AVE|ROAD|RD|DRIVE|DR|PLACE|PL|LANE|LN|BOULEVARD|BLVD|COURT|CT|WAY|TERRACE|TER|CIRCLE|PARKWAY|PKWY)\.?$/;

// Why this address isn't a street address, or null when it is one.
export function addressProblem(raw: string | null | undefined): Exclude<ParcelProblem, "no-coordinates"> | null {
  const address = (raw ?? "").trim().toUpperCase().replace(/\s+/g, " ");
  if (!address) return "empty";
  if (!/[A-Z]/.test(address)) return "gibberish";
  if (PO_BOX.test(address)) return null;
  if (INTERSECTION.test(address)) return "intersection";
  if (RELATIVE_LOCATION.test(address)) return "relative-location";
  const number = address.match(HOUSE_NUMBER);
  if (!number) return "no-house-number";
  const street = address.slice(number[0].length).trim();
  if (!/[A-Z]/.test(street)) return "no-street-name";
  if (STREET_TYPE_ONLY.test(street)) return "no-house-number";
  return null;
}

export const isValidAddress = (address: string | null | undefined) => addressProblem(address) === null;

// Why this parcel can't be in the game, or null when it can.
export function parcelProblem(p: { Address: string | null; Latitude: number | null; Longitude: number | null }): ParcelProblem | null {
  return addressProblem(p.Address) ?? (p.Latitude === null || p.Longitude === null ? "no-coordinates" : null);
}
