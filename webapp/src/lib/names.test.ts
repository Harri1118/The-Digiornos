import { expect, test } from "bun:test";
import { byName, compareNames } from "./names";

test("compareNames: case- and punctuation-insensitive", () => {
    expect(compareNames("tony soprano", "Tony Soprano")).toBe(0);
    expect(compareNames("A.J. Soprano", "AJ Soprano")).toBe(0);
    // "A.J." reads as "aj": right after "Adriana", before "Annalisa".
    expect(compareNames("Adriana La Cerva", "A.J. Soprano")).toBeLessThan(0);
    expect(compareNames("A.J. Soprano", "Annalisa Zucca")).toBeLessThan(0);
    expect(compareNames("Carmine Lupertazzi Jr.", "Carmine Lupertazzi Sr.")).toBeLessThan(0);
});

test("byName: a sorted copy, by the name shown", () => {
    const list = [
        { name: 'Salvatore "Big Pussy" Bonpensiero' },
        { name: "Dr. Jennifer Melfi" },
        { name: "Adriana La Cerva" },
        { name: "A.J. Soprano" },
        { name: "artie bucco" },
        { name: "Tony Soprano" },
        { name: "Tony Blundetto" },
    ];
    expect(byName(list).map((p) => p.name)).toEqual([
        "Adriana La Cerva",
        "A.J. Soprano",
        "artie bucco",
        "Dr. Jennifer Melfi",
        'Salvatore "Big Pussy" Bonpensiero',
        "Tony Blundetto",
        "Tony Soprano",
    ]);
    expect(list[0]!.name).toBe('Salvatore "Big Pussy" Bonpensiero'); // not sorted in place
});
