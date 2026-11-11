// Characters and players are always listed alphabetically by the name shown (the user's rule), so
// every list uses these. Case- and punctuation-insensitive: "A.J. Soprano" reads as "AJ" (right after
// "Adriana La Cerva"), "Dr. Jennifer Melfi" sorts under D, `Salvatore "Big Pussy" Bonpensiero` under S.
// Exception: rankings (Scoreboard, final standings) stay ordered by place.

const OPTIONS: Intl.CollatorOptions = { sensitivity: "base", ignorePunctuation: true };

export const compareNames = (a: string, b: string) => a.localeCompare(b, undefined, OPTIONS);

// A sorted copy (the original order, e.g. the dev ids player-1…, stays as it is).
export const byName = <T extends { name: string }>(list: readonly T[]): T[] => [...list].sort((a, b) => compareNames(a.name, b.name));
