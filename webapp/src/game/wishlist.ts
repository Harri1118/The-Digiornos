import type { Property } from "@/entities/property/property";
import { byPriceDesc } from "@/lib/propertyOrder";

// The wishlist: market listings I starred to keep an eye on. Only property ids are kept (never a
// copy of a Property); entries are looked up in the game's properties. Stored per game + player in
// localStorage, so a reload keeps it. A listing that leaves the market (bought, auctioned, foreclosed,
// taken off by a market refresh) drops out.

// What can be bought: nobody owns it and the bank hasn't foreclosed it (the "On the market" list).
export const isOnMarket = (p: Property) => p.owned_by === null && !p.foreclosed;

export const wishlistKey = (gameId: string, playerId: string) => `digiornos.wishlist.${gameId}.${playerId}`;

// Stored value → ids: anything but an array of integers reads as empty; duplicates dropped.
export function cleanWishlist(raw: unknown): number[] {
    if (!Array.isArray(raw)) return [];
    return [...new Set(raw.filter((id): id is number => Number.isInteger(id)))];
}

// Star / unstar: a starred one is removed; an unstarred one is added only while it's on the market.
export function toggleWishlist(ids: readonly number[], property: Property): number[] {
    if (ids.includes(property.id)) return ids.filter((id) => id !== property.id);
    return isOnMarket(property) ? [...ids, property.id] : [...ids];
}

// Keeps the ids still on the market (unknown ids go too). Returns the same array when nothing left,
// so callers can skip a write.
export function pruneWishlist(ids: number[], properties: readonly Property[]): number[] {
    const onMarket = new Set(properties.filter(isOnMarket).map((p) => p.id));
    const kept = ids.filter((id) => onMarket.has(id));
    return kept.length === ids.length ? ids : kept;
}

// The Wishlist section's rows: the starred listings still on the market, highest price first.
export function wishlistProperties(ids: readonly number[], properties: readonly Property[]): Property[] {
    const wanted = new Set(ids);
    return byPriceDesc(properties.filter((p) => wanted.has(p.id) && isOnMarket(p)));
}

export function loadWishlist(key: string): number[] {
    try {
        return cleanWishlist(JSON.parse(localStorage.getItem(key) ?? "null"));
    } catch {
        return []; // unreadable (or storage blocked)
    }
}

export function saveWishlist(key: string, ids: readonly number[]) {
    try {
        localStorage.setItem(key, JSON.stringify(ids));
    } catch {
        // Storage full or blocked: the wishlist still works until the page reloads.
    }
}
