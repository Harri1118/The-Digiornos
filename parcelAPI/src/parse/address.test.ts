import { describe, expect, test } from "bun:test";
import { addressProblem, isValidAddress, parcelProblem } from "./address";

// Real MapPLUTO addresses unless noted.
describe("addressProblem: valid street addresses", () => {
  test.each([
    "560 SENECA AVENUE",
    "148-34 58 AVENUE",           // Queens hyphenated
    "3485-3489 3 AVENUE",         // a range
    "25 BROADWAY",                // one-word street
    "272 EAST 3 STREET",
    "94A GREENWICH STREET",       // letter suffix
    "312-A BEACH 101 STREET",
    "39-27A 43 STREET",
    "71 1/2 MULBERRY STREET",     // half address
    "251/2 CATHERINE STREET",
    "194/200 DUPONT STREET",
    "41-26&24 44 STREET",         // "&" inside the house number, not between streets
    "3016 - 302 BEVERLEY ROAD",
    "1 AVENUE OF THE AMERICAS",   // "OF", but no distance
    "80 FT WASHINGTON AVENUE",    // FT = Fort
    "52 BOX STREET",              // a street called Box, not a PO box
    "1852 O'BRIEN AVENUE",
    "719 ST. NICHOLAS AVENUE",
    "2 ESPLANADE",
    "1 PIER 6",
    "N123 MAIN STREET",           // made up: letter-prefixed grid number (N123W456 style)
    "4100 W ROYAL LN STE 175",    // categorizer sample: a unit doesn't make it invalid
    "299 HWY 45 N",               // categorizer sample: a highway either
    "560 seneca avenue",          // case doesn't matter
  ])("%s", (address) => {
    expect(addressProblem(address)).toBeNull();
  });
});

describe("addressProblem: PO boxes are kept", () => {
  test.each(["PO BOX 805993", "P.O. BOX 12", "74 PO Box", "POST OFFICE BOX 9"])("%s", (address) => {
    expect(isValidAddress(address)).toBe(true);
  });
});

describe("addressProblem: invalid, with the reason", () => {
  test.each([
    ["", "empty"],
    ["   ", "empty"],
    [null, "empty"],
    ["145", "gibberish"],
    [" , ", "gibberish"],
    ["5955", "gibberish"],
    ["LIGHT FARMS WAY AND SWEETWATER WAY", "intersection"],
    ["12 MAIN STREET & 5 AVENUE", "intersection"],
    ["BROADWAY @ WALL STREET", "intersection"],
    ["7 MILES SW OF STERLING", "relative-location"],
    ["300 FT N OF 5 AVENUE", "relative-location"],
    ["BROADWAY", "no-house-number"],
    ["EAST 4 STREET", "no-house-number"],
    ["PETER MINUIT PLAZA", "no-house-number"],
    ["PIER 9", "no-house-number"],
    ["-000 57 AVENUE", "no-house-number"],
    ["3RD PLACE", "no-house-number"],          // an ordinal is a street, not a house number
    ["785EAST 34TH STREET", "no-house-number"],
    ["157STREET", "no-house-number"],
    ["38 STREET", "no-house-number"],          // 38th Street, no house number
    ["73 PLACE", "no-house-number"],
    ["64 ROAD", "no-house-number"],
    ["10 AVE.", "no-house-number"],
    ["DFW AP TERM 3E", "no-house-number"],     // categorizer sample: a landmark
    ["12A 5", "no-street-name"],               // letters only in the house number
  ] as const)("%p → %s", (address, reason) => {
    expect(addressProblem(address)).toBe(reason);
  });
});

describe("parcelProblem", () => {
  const parcel = { Address: "560 SENECA AVENUE", Latitude: 40.7, Longitude: -73.9 };
  test("a street address with coordinates is valid", () => expect(parcelProblem(parcel)).toBeNull());
  test("needs both coordinates", () => {
    expect(parcelProblem({ ...parcel, Latitude: null })).toBe("no-coordinates");
    expect(parcelProblem({ ...parcel, Longitude: null })).toBe("no-coordinates");
  });
  test("the address reason comes first", () => {
    expect(parcelProblem({ Address: "BROADWAY", Latitude: null, Longitude: null })).toBe("no-house-number");
  });
});
