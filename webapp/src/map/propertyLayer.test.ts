import { beforeAll, describe, expect, test } from "bun:test";
import type Graphic from "@arcgis/core/Graphic";
import type SimpleFillSymbol from "@arcgis/core/symbols/SimpleFillSymbol";
import type SimpleMarkerSymbol from "@arcgis/core/symbols/SimpleMarkerSymbol";
import { DEV_GAME_ID, HEALTH, type Property, type PropertyDetails } from "@/entities/property/property";
import { MAP_COLORS, SELECTED_COLOR } from "./colors";
import * as webMercatorUtils from "@arcgis/core/geometry/support/webMercatorUtils";
import { loadProjection } from "./projection";
import { MIN_SHAPE_PX, PropertyLayer } from "./propertyLayer";
import PARCELS from "./testParcels.json";

beforeAll(() => loadProjection());

const parcel = (i: number) => PARCELS[i] as unknown as PropertyDetails;
function property(i: number, changes: Partial<Property> = {}): Property {
  const d = parcel(i);
  return {
    id: d.BBL, game_id: DEV_GAME_ID, address: `BBL ${d.BBL}`, owned_by: null, worth: 1, status_health: HEALTH.INTACT, details: d,
    listed_at: null, vested: 0, uninsured: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false, ...changes,
  };
}
const bbls = (layer: { graphics: { toArray(): Graphic[] } }) => layer.graphics.toArray().map((g) => PropertyLayer.bblOf(g)).sort();
const rgb = (g: Graphic) => {
  const c = (g.symbol as SimpleFillSymbol | SimpleMarkerSymbol).color!;
  return [c.r, c.g, c.b];
};

describe("PropertyLayer.sync: diffed by BBL", () => {
  test("adds, recolours in place, removes; an unchanged sync keeps every graphic", () => {
    const layer = new PropertyLayer();
    const [a, b, c] = [property(0, { owned_by: "me" }), property(1, { owned_by: "bot" }), property(2)];
    layer.sync([a, b, c], "me", null);
    expect(bbls(layer.dots)).toEqual([a.id, b.id, c.id].sort());
    expect(bbls(layer.shapes)).toEqual([a.id, b.id, c.id].sort());
    const shapeA = layer.shapes.graphics.find((g) => PropertyLayer.bblOf(g) === a.id)!;
    expect(rgb(shapeA)).toEqual([...MAP_COLORS.mine]);

    // Same properties, new objects (a re-render): nothing re-created.
    const before = layer.shapes.graphics.toArray();
    layer.sync([{ ...a }, { ...b }, { ...c }], "me", null);
    expect(layer.shapes.graphics.toArray()).toEqual(before);

    // A burn turns it red, on the same graphic; a sale to someone else, blue.
    layer.sync([{ ...a, status_health: HEALTH.DISREPAIR }, b, { ...c, owned_by: "bot" }], "me", null);
    expect(layer.shapes.graphics.find((g) => PropertyLayer.bblOf(g) === a.id)).toBe(shapeA);
    expect(rgb(shapeA)).toEqual([...MAP_COLORS.destroyed]);
    expect(rgb(layer.dots.graphics.find((g) => PropertyLayer.bblOf(g) === c.id)!)).toEqual([...MAP_COLORS.theirs]);

    // Gone from the game: gone from the map.
    layer.sync([a, c], "me", null);
    expect(bbls(layer.dots)).toEqual([a.id, c.id].sort());
    expect(bbls(layer.shapes)).toEqual([a.id, c.id].sort());
  });

  test("the selected property gets the highlight outline, and loses it when deselected", () => {
    const layer = new PropertyLayer();
    const a = property(0);
    layer.sync([a], "me", a.id);
    const shape = layer.shapes.graphics.getItemAt(0)!;
    const outline = () => (shape.symbol as SimpleFillSymbol).outline!;
    expect([outline().color!.r, outline().color!.g, outline().color!.b]).toEqual([...SELECTED_COLOR]);
    layer.sync([a], "me", null);
    expect([outline().color!.r, outline().color!.g, outline().color!.b]).toEqual([...MAP_COLORS.unowned]);
  });

  test("no outline yet: a dot only; the outline arriving later adds the shape", () => {
    const layer = new PropertyLayer();
    const a = property(0);
    const noOutline = { ...a, details: { ...a.details!, points: null, parts: null } };
    layer.sync([noOutline], "me", null);
    expect(bbls(layer.dots)).toEqual([a.id]);
    expect(layer.shapes.graphics.length).toBe(0);
    layer.setResolution(0.01); // zoomed all the way in: still a dot, since there's no shape
    expect(layer.dots.graphics.getItemAt(0)!.visible).toBe(true);
    layer.sync([a], "me", null);
    expect(bbls(layer.shapes)).toEqual([a.id]);
    expect(layer.shapes.graphics.getItemAt(0)!.visible).toBe(true);
    expect(layer.dots.graphics.getItemAt(0)!.visible).toBe(false);
  });

  test("online, no parcel yet: nothing to draw until it arrives", () => {
    const layer = new PropertyLayer();
    layer.sync([{ ...property(0), details: null }], "me", null);
    expect(layer.dots.graphics.length + layer.shapes.graphics.length).toBe(0);
  });
});

describe("zoom: a shape when it's big enough on screen, else a dot", () => {
  test(`switches at ${MIN_SHAPE_PX} px`, () => {
    const layer = new PropertyLayer();
    const a = property(0);
    layer.sync([a], "me", null);
    const shape = layer.shapes.graphics.getItemAt(0)!;
    const dot = layer.dots.graphics.getItemAt(0)!;
    const size = Math.max(shape.geometry!.extent!.width, shape.geometry!.extent!.height);
    layer.setResolution(size / (MIN_SHAPE_PX - 1)); // zoomed out: a few px wide
    expect([shape.visible, dot.visible]).toEqual([false, true]);
    layer.setResolution(size / (MIN_SHAPE_PX + 1));
    expect([shape.visible, dot.visible]).toEqual([true, false]);
  });
});

describe("homeExtent: my properties, else everyone's", () => {
  test("fits mine when I have some, else all; none on the map → null", () => {
    const layer = new PropertyLayer();
    expect(layer.homeExtent("me")).toBeNull();
    const mine = property(0, { owned_by: "me" });
    const others = [property(5), property(9, { owned_by: "bot" })];
    layer.sync([mine, ...others], "me", null);
    const home = layer.homeExtent("me")!;
    const mineShape = layer.shapes.graphics.find((g) => PropertyLayer.bblOf(g) === mine.id)!.geometry!.extent!;
    expect(home.contains(mineShape)).toBe(true);
    expect(home.width).toBeLessThan(5_000); // just my house's neighbourhood, not the other boroughs
    expect(home.width).toBeGreaterThanOrEqual(1_500);
    const all = layer.homeExtent("nobody")!;
    for (const g of layer.shapes.graphics.toArray()) expect(all.contains(g.geometry!.extent!)).toBe(true);
  });
});

describe("extentOf: where a property is, for zooming to it", () => {
  test("its projected outline's extent; its point while it has no outline; null when it isn't on the map", () => {
    const layer = new PropertyLayer();
    const a = property(0);
    const b = property(1);
    const bNoOutline = { ...b, details: { ...b.details!, points: null, parts: null } };
    expect(layer.extentOf(a.id)).toBeNull();
    layer.sync([a, bNoOutline], "me", null);

    const shape = layer.shapes.graphics.find((g) => PropertyLayer.bblOf(g) === a.id)!.geometry!.extent!;
    const ea = layer.extentOf(a.id)!;
    expect([ea.xmin, ea.ymin, ea.xmax, ea.ymax]).toEqual([shape.xmin, shape.ymin, shape.xmax, shape.ymax]);
    // A copy: expanding it doesn't move the graphic.
    ea.expand(3);
    expect(layer.extentOf(a.id)!.width).toBe(shape.width);

    const [x, y] = webMercatorUtils.lngLatToXY(b.details!.Longitude, b.details!.Latitude);
    const eb = layer.extentOf(b.id)!;
    expect(eb.width).toBeLessThan(5);
    expect(eb.center!.x).toBeCloseTo(x, 3);
    expect(eb.center!.y).toBeCloseTo(y, 3);

    // The outline arrives: now its extent. Gone from the game: null.
    layer.sync([a, b], "me", null);
    expect(layer.extentOf(b.id)!.width).toBeGreaterThan(5);
    layer.sync([a], "me", null);
    expect(layer.extentOf(b.id)).toBeNull();
  });
});
