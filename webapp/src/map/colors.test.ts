import { expect, test } from "bun:test";
import { HEALTH } from "@/entities/property/property";
import { MAP_COLORS, propertyColor } from "./colors";

const p = (owned_by: string | null, status_health = HEALTH.INTACT, foreclosed = false) => ({ owned_by, status_health, foreclosed });

test("from the viewer's side: mine green, someone else's blue, unowned gray", () => {
  expect(propertyColor(p("me"), "me")).toBe("mine");
  expect(propertyColor(p("me", HEALTH.ENHANCED), "me")).toBe("mine");
  expect(propertyColor(p("bot"), "me")).toBe("theirs");
  expect(propertyColor(p("me"), "bot")).toBe("theirs"); // the same property, seen by the other player
  expect(propertyColor(p(null), "me")).toBe("unowned");
});

test("burnt is red whoever owns it; foreclosed (always burnt) is gray", () => {
  expect(propertyColor(p("me", HEALTH.DISREPAIR), "me")).toBe("destroyed");
  expect(propertyColor(p("bot", HEALTH.DISREPAIR), "me")).toBe("destroyed");
  expect(propertyColor(p(null, HEALTH.DISREPAIR), "me")).toBe("destroyed");
  expect(propertyColor(p(null, HEALTH.DISREPAIR, true), "me")).toBe("unowned");
});

test("four distinct colours, as RGB", () => {
  const all = Object.values(MAP_COLORS).map((c) => c.join());
  expect(new Set(all).size).toBe(4);
  for (const c of Object.values(MAP_COLORS)) expect(c.every((v) => Number.isInteger(v) && v >= 0 && v <= 255)).toBe(true);
});
