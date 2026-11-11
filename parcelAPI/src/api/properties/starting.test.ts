import { describe, expect, test } from "bun:test";
import { buildHomeIndex, isStartingHome, milesBetween, pickStartingHomes, type HomeRow } from "./starting";

const home = (BBL: number, lat: number, lon: number, price: number, extra: Partial<HomeRow> = {}): HomeRow => ({
  BBL, Latitude: lat, Longitude: lon, curmkttot: price, curtaxclass: "1", Shape_Area: 2000, Address: `${BBL} MAIN STREET`, ...extra,
});
// A scripted rng: returns the given values in order, then 0.
const rolls = (...v: number[]) => () => v.shift() ?? 0;

describe("isStartingHome", () => {
  test("a class-1 house with a lot and a house-number address", () => {
    expect(isStartingHome(home(1, 40.7, -74, 300_000))).toBe(true);
    expect(isStartingHome(home(1, 40.7, -74, 300_000, { curtaxclass: "1B" }))).toBe(false); // vacant land
    expect(isStartingHome(home(1, 40.7, -74, 300_000, { Shape_Area: 400 }))).toBe(false);
    expect(isStartingHome(home(1, 40.7, -74, 0))).toBe(false);
    expect(isStartingHome(home(1, 40.7, -74, 300_000, { Address: "73 PLACE" }))).toBe(false); // a street, no house number
    expect(isStartingHome(home(1, 40.7, -74, 300_000, { Address: "41-29 38 STREET" }))).toBe(true);
  });
});

describe("pickStartingHomes", () => {
  // Two neighbourhoods 10 miles apart, each with a cheap and a pricey house 0.2 miles apart.
  const west = [home(1, 40.7, -74.0, 500_000), home(2, 40.7, -74.0 + 0.2 / 52.4, 200_000)];
  const east = [home(3, 40.7, -74.0 + 10 / 52.4, 900_000), home(4, 40.7, -74.0 + 10.2 / 52.4, 400_000)];
  const index = buildHomeIndex([...west, ...east]);
  const bbls = (rows: number[]) => rows.map((i) => index.bbl[i]);

  test("takes the cheapest house near the random spot", () => {
    // spot = row 0 (BBL 1, west): cheapest within 1 mile is BBL 2
    expect(bbls(pickStartingHomes(index, { amount: 1, minMiles: 3, radiusMiles: 1, exclude: new Set(), keepAwayFrom: [] }, rolls(0)))).toEqual([2]);
  });

  test("a second start is far from the first", () => {
    const picked = bbls(pickStartingHomes(index, { amount: 2, minMiles: 3, radiusMiles: 1, exclude: new Set(), keepAwayFrom: [] }, rolls(0, 0, 0.6)));
    expect(picked).toEqual([2, 4]); // west's cheapest, then east's cheapest (west is too close)
  });

  test("keeps away from other players' starts", () => {
    const picked = bbls(pickStartingHomes(index, { amount: 1, minMiles: 3, radiusMiles: 1, exclude: new Set(), keepAwayFrom: [[40.7, -74.0]] }, rolls(0, 0.6)));
    expect(picked).toEqual([4]);
  });

  test("relaxes the distance rather than giving up when the city is crowded", () => {
    const picked = pickStartingHomes(index, { amount: 4, minMiles: 50, radiusMiles: 1, exclude: new Set(), keepAwayFrom: [] });
    expect(picked).toHaveLength(4);
    expect(new Set(picked).size).toBe(4);
  });

  test("never picks excluded houses", () => {
    const picked = bbls(pickStartingHomes(index, { amount: 1, minMiles: 0, radiusMiles: 1, exclude: new Set([2]), keepAwayFrom: [] }, rolls(0)));
    expect(picked).toEqual([1]);
  });

  test("milesBetween: 1 degree of latitude is 69 miles", () => {
    expect(milesBetween(40, -74, 41, -74)).toBeCloseTo(69, 5);
  });
});
