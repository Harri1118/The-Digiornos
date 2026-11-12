import { expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { HEALTH, type Property, type PropertyDetails } from "@/entities/property/property";
import { PROPERTY_ART, propertyPicture } from "./propertyArt";
import house from "@/assets/house.svg";
import houseEnhanced from "@/assets/house-enhanced.svg";
import houseBurnt from "@/assets/house-burnt.svg";

// The parcel API's 11 labels (parcelAPI/src/parse/propertyType.ts, PROPERTY_TYPES).
const LABELS = [
    "One & two family homes", "Multi-family walk-up", "Multi-family elevator", "Mixed residential + commercial",
    "Commercial & office", "Industrial & manufacturing", "Transportation & utility",
    "Public facilities & institutions", "Open space & recreation", "Parking", "Vacant land",
];

const prop = (type: string | null, status_health = HEALTH.INTACT, foreclosed = false) =>
    ({ status_health, foreclosed, details: type === null ? null : ({ PropertyType: type } as PropertyDetails) }) as Pick<Property, "status_health" | "foreclosed" | "details">;

test("every type × state resolves to its own existing file", () => {
    expect(Object.keys(PROPERTY_ART).sort()).toEqual([...LABELS].sort());
    const seen = new Set<string>();
    for (const label of LABELS) for (const health of [HEALTH.INTACT, HEALTH.ENHANCED, HEALTH.DISREPAIR]) {
        const { src, alt } = propertyPicture(prop(label, health));
        expect(existsSync(src)).toBe(true);
        expect(alt.length).toBeGreaterThan(0);
        seen.add(src);
    }
    expect(seen.size).toBe(33);
});

test("unknown, missing or null type → the house set", () => {
    for (const p of [prop(null), prop("Spaceport"), prop("")]) expect(propertyPicture(p)).toEqual({ src: house, alt: "House" });
    expect(propertyPicture(prop(null, HEALTH.ENHANCED)).src).toBe(houseEnhanced);
    expect(propertyPicture(prop(undefined as unknown as string, HEALTH.DISREPAIR)).src).toBe(houseBurnt);
});

test("burnt wins; foreclosed shows burnt", () => {
    expect(propertyPicture(prop("Parking", HEALTH.DISREPAIR))).toEqual({ src: PROPERTY_ART.Parking!.burnt, alt: "Burnt parking lot" });
    expect(propertyPicture(prop("Parking", HEALTH.ENHANCED, true)).src).toBe(PROPERTY_ART.Parking!.burnt);
    expect(propertyPicture(prop("Parking", HEALTH.INTACT, true)).src).toBe(PROPERTY_ART.Parking!.burnt);
    expect(propertyPicture(prop("Vacant land", HEALTH.ENHANCED))).toEqual({ src: PROPERTY_ART["Vacant land"]!.enhanced, alt: "Renovated vacant lot" });
    expect(propertyPicture(prop("Vacant land")).alt).toBe("Vacant lot");
});
