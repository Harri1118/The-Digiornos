import type { Property } from "@/entities/property/property";
import { compareNames } from "./names";

// The "On the market" list's order (the user's call, 2026-11-13): by the price shown (worth), highest
// first; ties by address, then id, so the order is stable and never jitters between renders.
export const byPriceDesc = (list: readonly Property[]): Property[] =>
    [...list].sort((a, b) => b.worth - a.worth || compareNames(a.address, b.address) || a.id - b.id);
