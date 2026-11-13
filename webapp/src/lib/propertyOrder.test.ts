import { describe, expect, test } from "bun:test";
import type { Property } from "@/entities/property/property";
import { byPriceDesc } from "./propertyOrder";

const p = (id: number, worth: number, address: string) => ({ id, worth, address }) as Property;

describe("byPriceDesc", () => {
    test("highest price first", () => {
        const list = [p(1, 7_790, "A"), p(2, 25_040, "B"), p(3, 14_880, "C"), p(4, 8_570, "D")];
        expect(byPriceDesc(list).map((x) => x.worth)).toEqual([25_040, 14_880, 8_570, 7_790]);
    });
    test("ties by address, then id; stable across calls", () => {
        const list = [p(3, 5_000, "B ST"), p(1, 5_000, "A ST"), p(2, 5_000, "A ST")];
        expect(byPriceDesc(list).map((x) => x.id)).toEqual([1, 2, 3]);
        expect(byPriceDesc([...list].reverse()).map((x) => x.id)).toEqual([1, 2, 3]);
    });
    test("doesn't mutate its input", () => {
        const list = [p(1, 1, "A"), p(2, 2, "B")];
        byPriceDesc(list);
        expect(list.map((x) => x.id)).toEqual([1, 2]);
    });
});
