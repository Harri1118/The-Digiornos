import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { HEALTH, type Property } from "@/entities/property/property";
import { cleanWishlist, loadWishlist, pruneWishlist, saveWishlist, toggleWishlist, wishlistKey, wishlistProperties } from "./wishlist";

const prop = (id: number, extra: Partial<Property> = {}): Property => ({
    id, game_id: "g", address: `${id} BROADWAY`, owned_by: null, worth: 10_000, status_health: HEALTH.INTACT,
    details: null, listed_at: null, vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...extra,
});

describe("toggleWishlist", () => {
    test("adds a listing on the market, removes it on the second click", () => {
        const p = prop(1);
        const added = toggleWishlist([], p);
        expect(added).toEqual([1]);
        expect(toggleWishlist(added, p)).toEqual([]);
    });

    test("only listings on the market can be added", () => {
        expect(toggleWishlist([], prop(1, { owned_by: "me" }))).toEqual([]);
        expect(toggleWishlist([], prop(2, { foreclosed: true }))).toEqual([]);
        expect(toggleWishlist([], prop(3, { owned_by: "player-2", on_auction: true }))).toEqual([]);
    });

    test("a starred one that left the market can still be removed", () => {
        expect(toggleWishlist([1, 2], prop(1, { owned_by: "player-2" }))).toEqual([2]);
    });
});

describe("pruneWishlist", () => {
    const market = [prop(1), prop(2), prop(3)];

    test("keeps everything still on the market (same array: no write needed)", () => {
        const ids = [1, 3];
        expect(pruneWishlist(ids, market)).toBe(ids);
    });

    test("a market refresh took a listing off (gone from the game)", () => {
        expect(pruneWishlist([1, 2], [prop(1), prop(3)])).toEqual([1]);
    });

    test("someone bought it", () => {
        expect(pruneWishlist([1, 2], [prop(1), prop(2, { owned_by: "player-3" }), prop(3)])).toEqual([1]);
    });

    test("foreclosed", () => {
        expect(pruneWishlist([1, 2], [prop(1, { foreclosed: true }), prop(2)])).toEqual([2]);
    });

    test("unknown ids loaded from storage go once the properties are in", () => {
        expect(pruneWishlist([99, 1, 42], market)).toEqual([1]);
    });
});

test("wishlistProperties: the starred listings on the market, highest price first", () => {
    const properties = [prop(1, { worth: 5_000 }), prop(2, { worth: 90_000 }), prop(3, { worth: 20_000 }), prop(4, { worth: 1e6, owned_by: "me" })];
    expect(wishlistProperties([1, 2, 3, 4, 77], properties).map((p) => p.id)).toEqual([2, 3, 1]);
});

test("cleanWishlist: garbage and wrong shapes read as empty; ids kept once", () => {
    expect(cleanWishlist(null)).toEqual([]);
    expect(cleanWishlist("1,2")).toEqual([]);
    expect(cleanWishlist({ 0: 1 })).toEqual([]);
    expect(cleanWishlist([1, "2", 2.5, null, {}, 3, 1, NaN])).toEqual([1, 3]);
});

describe("load / save", () => {
    const store = new Map<string, string>();
    let saved: Storage;
    beforeEach(() => {
        store.clear();
        saved = globalThis.localStorage;
        globalThis.localStorage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) } as unknown as Storage;
    });
    afterEach(() => {
        globalThis.localStorage = saved;
    });

    test("per game and player", () => {
        expect(wishlistKey("dev", "player-0")).toBe("digiornos.wishlist.dev.player-0");
        saveWishlist(wishlistKey("g1", "a"), [3, 1]);
        expect(loadWishlist(wishlistKey("g1", "a"))).toEqual([3, 1]);
        expect(loadWishlist(wishlistKey("g1", "b"))).toEqual([]);
        expect(loadWishlist(wishlistKey("g2", "a"))).toEqual([]);
    });

    test("unreadable or wrong-shaped values load as empty", () => {
        store.set("k1", "{not json");
        store.set("k2", JSON.stringify({ ids: [1] }));
        store.set("k3", JSON.stringify([1, "x", 2]));
        expect(loadWishlist("k1")).toEqual([]);
        expect(loadWishlist("k2")).toEqual([]);
        expect(loadWishlist("k3")).toEqual([1, 2]);
    });
});
