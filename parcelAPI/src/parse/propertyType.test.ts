import { describe, expect, test } from "bun:test";
import { derivePropertyType, PROPERTY_TYPES, type PropertyType, type PropertyTypeInput } from "./propertyType";

const none: PropertyTypeInput = { LandUse: null, BldgClass: null, NumFloors: null, curtaxclass: null, AssessLand: null, AssessTot: null };
const derive = (p: Partial<PropertyTypeInput>) => derivePropertyType({ ...none, ...p });

test("the 11 labels, in land-use order", () => {
  // ("10" and "11" are integer keys, so Object.values would list them first.)
  const codes = Object.keys(PROPERTY_TYPES).sort() as (keyof typeof PROPERTY_TYPES)[];
  expect(codes.map((c) => PROPERTY_TYPES[c])).toEqual([
    "One & two family homes", "Multi-family walk-up", "Multi-family elevator", "Mixed residential + commercial",
    "Commercial & office", "Industrial & manufacturing", "Transportation & utility", "Public facilities & institutions",
    "Open space & recreation", "Parking", "Vacant land",
  ]);
});

describe("1. LandUse decides when present", () => {
  test("every code maps to its label", () => {
    for (const [code, label] of Object.entries(PROPERTY_TYPES)) expect(derive({ LandUse: code })).toEqual({ type: label, source: "landuse" });
  });
  test("wins over the building and tax classes", () => {
    expect(derive({ LandUse: "10", BldgClass: "A1", curtaxclass: "1" })).toEqual({ type: "Parking", source: "landuse" });
  });
  test("an unpadded code reads the same", () => expect(derive({ LandUse: "5" }).type).toBe("Commercial & office"));
  test("an unknown code is skipped", () => expect(derive({ LandUse: "99", BldgClass: "V0" })).toEqual({ type: "Vacant land", source: "bldgclass" }));
});

describe("2. BldgClass first letter", () => {
  test.each([
    ["A1", "One & two family homes"], ["B2", "One & two family homes"],
    ["C0", "Multi-family walk-up"], ["CB", "Multi-family walk-up"],
    ["D4", "Multi-family elevator"], ["DB", "Multi-family elevator"],
    ["S1", "Mixed residential + commercial"],
    ["K1", "Commercial & office"], ["O4", "Commercial & office"], ["H2", "Commercial & office"], ["J1", "Commercial & office"],
    ["E1", "Industrial & manufacturing"], ["F5", "Industrial & manufacturing"], ["L1", "Industrial & manufacturing"],
    ["U1", "Transportation & utility"], ["T2", "Transportation & utility"],
    ["M1", "Public facilities & institutions"], ["W1", "Public facilities & institutions"], ["I1", "Public facilities & institutions"],
    ["N2", "Public facilities & institutions"], ["P7", "Public facilities & institutions"], ["Y5", "Public facilities & institutions"],
    ["Q1", "Open space & recreation"], ["QG", "Open space & recreation"],
    ["G1", "Parking"],
    ["V0", "Vacant land"], ["VG", "Vacant land"],
  ])("%s → %s", (BldgClass, type) => {
    expect(derive({ BldgClass })).toEqual({ type: type as PropertyType, source: "bldgclass" });
  });

  test("condos (R) by height: 7+ floors is an elevator building", () => {
    expect(derive({ BldgClass: "R0", NumFloors: 12 }).type).toBe("Multi-family elevator");
    expect(derive({ BldgClass: "R0", NumFloors: 4 }).type).toBe("Multi-family walk-up");
  });
  test("a condo without a height, and Z (miscellaneous), decide nothing", () => {
    expect(derive({ BldgClass: "R0", curtaxclass: "4" })).toEqual({ type: "Commercial & office", source: "taxclass" });
    expect(derive({ BldgClass: "Z9", curtaxclass: "1B" })).toEqual({ type: "Vacant land", source: "taxclass" });
  });
});

describe("3. tax class", () => {
  test.each([
    ["1", "One & two family homes"], ["1A", "One & two family homes"], ["1C", "One & two family homes"],
    ["1B", "Vacant land"],
    ["2A", "Multi-family walk-up"], ["2B", "Multi-family walk-up"], ["2C", "Multi-family walk-up"], ["2", "Multi-family walk-up"],
    ["3", "Transportation & utility"],
    ["4", "Commercial & office"], ["4A", "Commercial & office"],
  ])("%s → %s", (curtaxclass, type) => {
    expect(derive({ curtaxclass })).toEqual({ type: type as PropertyType, source: "taxclass" });
  });
  test("class 2 in a tall building is an elevator building", () => {
    expect(derive({ curtaxclass: "2", NumFloors: 20 }).type).toBe("Multi-family elevator");
  });
});

describe("4. inferred", () => {
  test("vacant land when the land is ≥ 95% of the value (or there's no building value)", () => {
    expect(derive({ AssessLand: 96, AssessTot: 100 })).toEqual({ type: "Vacant land", source: "inferred" });
    expect(derive({ AssessLand: 500, AssessTot: 500 })).toEqual({ type: "Vacant land", source: "inferred" });
  });
  test("otherwise, and whenever nothing decides, one & two family homes", () => {
    expect(derive({ AssessLand: 50, AssessTot: 100 })).toEqual({ type: "One & two family homes", source: "inferred" });
    expect(derive({})).toEqual({ type: "One & two family homes", source: "inferred" });
    expect(derive({ AssessLand: 0, AssessTot: 0 })).toEqual({ type: "One & two family homes", source: "inferred" });
    expect(derive({ BldgClass: "Z7", curtaxclass: "9" })).toEqual({ type: "One & two family homes", source: "inferred" });
  });
});
