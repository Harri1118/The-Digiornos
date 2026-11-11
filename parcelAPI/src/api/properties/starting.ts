// Starting properties: each joining player gets the cheapest real house near a random spot that is
// far from every other player's start. Pure functions over an in-memory index (no database), so
// they're testable; api.ts builds the index once at startup.

// Distances in miles: one degree of latitude is ~69 miles; one of longitude ~52.4 at NYC's latitude.
const MILES_PER_LAT = 69.0;
const MILES_PER_LON = 52.4;
const CELL_MILES = 0.5; // grid cell size for "what's near here" lookups

export type HomeRow = { BBL: number; Latitude: number; Longitude: number; curmkttot: number; curtaxclass: string | null; Shape_Area: number | null; Address: string };

// A real one-to-three-family house: tax class 1 (not 1A condos, 1B vacant land, ...), a price, a lot of
// at least 1,000 sq ft, and an address with a house number and a street ("40 KEUNE COURT", not "73 PLACE").
export function isStartingHome(r: HomeRow): boolean {
  return r.curtaxclass === "1" && r.curmkttot > 0 && (r.Shape_Area ?? 0) >= 1000 && /^\d+(-\d+)?[A-Z]?\s+\S+\s+\S/.test(r.Address);
}

export type HomeIndex = {
  bbl: Float64Array;
  lat: Float64Array;
  lon: Float64Array;
  price: Float64Array;
  cells: Map<string, number[]>; // grid cell → row numbers
};

const cellOf = (lat: number, lon: number) => [Math.floor((lat * MILES_PER_LAT) / CELL_MILES), Math.floor((lon * MILES_PER_LON) / CELL_MILES)] as const;

export function buildHomeIndex(rows: HomeRow[]): HomeIndex {
  const homes = rows.filter(isStartingHome);
  const index: HomeIndex = {
    bbl: Float64Array.from(homes, (r) => r.BBL),
    lat: Float64Array.from(homes, (r) => r.Latitude),
    lon: Float64Array.from(homes, (r) => r.Longitude),
    price: Float64Array.from(homes, (r) => r.curmkttot),
    cells: new Map(),
  };
  homes.forEach((r, i) => {
    const key = cellOf(r.Latitude, r.Longitude).join(",");
    const cell = index.cells.get(key);
    if (cell) cell.push(i);
    else index.cells.set(key, [i]);
  });
  return index;
}

export const milesBetween = (lat1: number, lon1: number, lat2: number, lon2: number) =>
  Math.hypot((lat1 - lat2) * MILES_PER_LAT, (lon1 - lon2) * MILES_PER_LON);

export type PickOptions = {
  amount: number;
  minMiles: number;    // how far each start must be from every other start (relaxed if the city runs out of room)
  radiusMiles: number; // how far around the random spot to look for the cheapest house
  exclude: Set<number>; // BBLs that can't be picked (e.g. already in the game)
  keepAwayFrom: [number, number][]; // [lat, lon] of the other players' starts
};

const ATTEMPTS = 300;  // random spots tried before relaxing the distance
const RELAXATIONS = 4; // each halves minMiles; after the last, any distance (everyone must get a start)

// Row numbers of up to `amount` homes. Each: pick a random home as the spot; if it's far enough from
// every start so far, take the cheapest home within radiusMiles of it that is also far enough.
export function pickStartingHomes(index: HomeIndex, opts: PickOptions, rng: () => number = Math.random): number[] {
  const n = index.bbl.length;
  const taken = [...opts.keepAwayFrom];
  const picked: number[] = [];
  let minMiles = opts.minMiles;
  const farEnough = (i: number) => taken.every(([lat, lon]) => milesBetween(index.lat[i]!, index.lon[i]!, lat, lon) >= minMiles);

  while (picked.length < opts.amount && n > 0) {
    let found = -1;
    for (let relax = 0; relax <= RELAXATIONS && found < 0; relax++) {
      for (let attempt = 0; attempt < ATTEMPTS && found < 0; attempt++) {
        const spot = Math.floor(rng() * n);
        if (!farEnough(spot)) continue;
        found = cheapestNear(index, spot, opts.radiusMiles, (i) => !opts.exclude.has(index.bbl[i]!) && !picked.includes(i) && farEnough(i));
      }
      if (found < 0) minMiles = relax < RELAXATIONS - 1 ? minMiles / 2 : 0;
    }
    if (found < 0) break; // nothing left that fits
    picked.push(found);
    taken.push([index.lat[found]!, index.lon[found]!]);
  }
  return picked;
}

function cheapestNear(index: HomeIndex, spot: number, radiusMiles: number, allowed: (i: number) => boolean): number {
  const lat = index.lat[spot]!;
  const lon = index.lon[spot]!;
  const [row, col] = cellOf(lat, lon);
  const reach = Math.ceil(radiusMiles / CELL_MILES);
  let best = -1;
  for (let r = row - reach; r <= row + reach; r++) {
    for (let c = col - reach; c <= col + reach; c++) {
      for (const i of index.cells.get(`${r},${c}`) ?? []) {
        if (milesBetween(lat, lon, index.lat[i]!, index.lon[i]!) > radiusMiles || !allowed(i)) continue;
        if (best < 0 || index.price[i]! < index.price[best]!) best = i;
      }
    }
  }
  return best;
}
