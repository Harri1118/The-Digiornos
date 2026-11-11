// What kind of property a parcel is: one of MapPLUTO's 11 land-use categories (data dictionary,
// "LAND USE CATEGORY" and Appendix D). Derived in order from the first source that decides:
//   1. landuse   - MapPLUTO LandUse (~99.7% of parcels)
//   2. bldgclass - the first letter of BldgClass (Appendix C / D)
//   3. taxclass  - the roll's tax class (curtaxclass)
//   4. inferred  - vacant land when the land is (nearly) all the value, otherwise one & two family homes,
//                  which is also the default whenever nothing else decides.

export const PROPERTY_TYPES = {
  "01": "One & two family homes",
  "02": "Multi-family walk-up",
  "03": "Multi-family elevator",
  "04": "Mixed residential + commercial",
  "05": "Commercial & office",
  "06": "Industrial & manufacturing",
  "07": "Transportation & utility",
  "08": "Public facilities & institutions",
  "09": "Open space & recreation",
  "10": "Parking",
  "11": "Vacant land",
} as const;

export type LandUseCode = keyof typeof PROPERTY_TYPES;
export type PropertyType = (typeof PROPERTY_TYPES)[LandUseCode];
export type PropertyTypeSource = "landuse" | "bldgclass" | "taxclass" | "inferred";

export interface PropertyTypeInput {
  LandUse: string | null;
  BldgClass: string | null;
  NumFloors: number | null;
  curtaxclass: string | null; // the roll's own tax class (not one borrowed from neighbours)
  AssessLand: number | null;
  AssessTot: number | null;
}

// Building-class letter → land use, following Appendix D where a letter maps to one category, and its most
// common category where it doesn't: H (hotels) → commercial, P (public assembly) and Y (government) →
// public facilities. R (condos) depends on the height; Z (miscellaneous: easements, "other") decides nothing.
const BY_LETTER: Record<string, LandUseCode> = {
  A: "01", B: "01",
  C: "02",
  D: "03",
  S: "04",
  H: "05", J: "05", K: "05", O: "05",
  E: "06", F: "06", L: "06",
  T: "07", U: "07",
  I: "08", M: "08", N: "08", P: "08", W: "08", Y: "08",
  Q: "09",
  G: "10",
  V: "11",
};

// New York requires an elevator above six storeys.
const ELEVATOR_FLOORS = 7;
const byHeight = (floors: number | null): LandUseCode | null =>
  floors === null || floors <= 0 ? null : floors >= ELEVATOR_FLOORS ? "03" : "02";

const VACANT_LAND_SHARE = 0.95;

function fromBldgClass(bldgClass: string | null, floors: number | null): LandUseCode | null {
  const letter = bldgClass?.trim().toUpperCase()[0];
  if (!letter) return null;
  if (letter === "R") return byHeight(floors);
  return BY_LETTER[letter] ?? null;
}

function fromTaxClass(taxClass: string | null, floors: number | null): LandUseCode | null {
  const tc = taxClass?.trim().toUpperCase();
  if (!tc) return null;
  if (tc === "1B") return "11"; // vacant land zoned residential
  if (tc.startsWith("1")) return "01";
  if (tc === "2") return byHeight(floors) ?? "02"; // rentals over 10 units: walk-up unless tall
  if (tc.startsWith("2")) return "02";             // 2A-2C: 4-10 units
  if (tc === "3") return "07";                     // utility property
  if (tc.startsWith("4")) return "05";
  return null;
}

export function derivePropertyType(p: PropertyTypeInput): { type: PropertyType; source: PropertyTypeSource } {
  const landUse = p.LandUse?.trim().padStart(2, "0");
  if (landUse && landUse in PROPERTY_TYPES) return { type: PROPERTY_TYPES[landUse as LandUseCode], source: "landuse" };
  const bldg = fromBldgClass(p.BldgClass, p.NumFloors);
  if (bldg) return { type: PROPERTY_TYPES[bldg], source: "bldgclass" };
  const tax = fromTaxClass(p.curtaxclass, p.NumFloors);
  if (tax) return { type: PROPERTY_TYPES[tax], source: "taxclass" };
  // Parcels that get this far have no roll row, so the land share comes from MapPLUTO's assessed values.
  const total = p.AssessTot ?? 0;
  const land = p.AssessLand ?? 0;
  const vacant = total > 0 && land / total >= VACANT_LAND_SHARE;
  return { type: PROPERTY_TYPES[vacant ? "11" : "01"], source: "inferred" };
}
