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

describe("addressProblem: streets without a house number are kept", () => {
  test.each([
    "CARDER ROAD",
    "PETER MINUIT PLAZA",
    "PIER 9",
    "EAST 4 STREET",
    "BROADWAY",
    "1 AVENUE",                   // 1st Avenue
    "38 STREET",                  // 38th Street
    "10 AVE.",
    "3RD PLACE",                  // ordinal
    "785EAST 34TH STREET",        // glued
    "157STREET",
    "12A 5",
    "LIGHT FARMS WAY AND SWEETWATER WAY", // intersections and relative locations too: the rule only needs a letter
    "7 MILES SW OF STERLING",
  ])("%s", (address) => {
    expect(addressProblem(address)).toBeNull();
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
    ["-", "gibberish"],
    ["148-34", "gibberish"],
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
  test("a street with no house number is valid", () => {
    expect(parcelProblem({ ...parcel, Address: "CARDER ROAD" })).toBeNull();
  });
  test("the address reason comes first", () => {
    expect(parcelProblem({ Address: "145", Latitude: null, Longitude: null })).toBe("gibberish");
  });
});
