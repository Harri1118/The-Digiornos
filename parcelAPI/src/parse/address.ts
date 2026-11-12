// Is a parcel a real, mappable place? Used by the importer (invalid parcels are never inserted) and by the
// API (a pick that somehow fails is replaced). NYC parcel addresses are only "<house number> <street>"
// ("148-34 58 AVENUE", "560 SENECA AVENUE") or a street alone, never a city, state or ZIP.
//
// Valid: an address with at least one letter, and coordinates. That keeps house-number addresses, PO boxes and
// streets with no house number ("CARDER ROAD", "PIER 9", "38 STREET", "3RD PLACE", "785EAST 34TH STREET"),
// which are mostly vacant land, open space or parking. Invalid: blank, gibberish (no letters: "145", "-"),
// or no coordinates (it can't be put on the map). The ZIP code and the address format never make a parcel invalid.

export type ParcelProblem =
  | "empty"            // blank
  | "gibberish"        // no letters at all ("145", "-")
  | "no-coordinates";  // no Latitude / Longitude

export const PARCEL_PROBLEMS: ParcelProblem[] = ["empty", "gibberish", "no-coordinates"];

// Why this address can't be a parcel's address, or null when it can.
export function addressProblem(raw: string | null | undefined): Exclude<ParcelProblem, "no-coordinates"> | null {
  const address = (raw ?? "").trim();
  if (!address) return "empty";
  if (!/[A-Z]/i.test(address)) return "gibberish";
  return null;
}

export const isValidAddress = (address: string | null | undefined) => addressProblem(address) === null;

// Why this parcel can't be in the game, or null when it can.
export function parcelProblem(p: { Address: string | null; Latitude: number | null; Longitude: number | null }): ParcelProblem | null {
  return addressProblem(p.Address) ?? (p.Latitude === null || p.Longitude === null ? "no-coordinates" : null);
}
