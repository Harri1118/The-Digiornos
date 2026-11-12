import Graphic from "@arcgis/core/Graphic";
import GraphicsLayer from "@arcgis/core/layers/GraphicsLayer";
import Extent from "@arcgis/core/geometry/Extent";
import Point from "@arcgis/core/geometry/Point";
import type Polygon from "@arcgis/core/geometry/Polygon";
import SpatialReference from "@arcgis/core/geometry/SpatialReference";
import * as webMercatorUtils from "@arcgis/core/geometry/support/webMercatorUtils";
import SimpleFillSymbol from "@arcgis/core/symbols/SimpleFillSymbol";
import SimpleMarkerSymbol from "@arcgis/core/symbols/SimpleMarkerSymbol";
import type { Property } from "@/entities/property/property";
import { MAP_COLORS, propertyColor, SELECTED_COLOR, type MapColor } from "./colors";
import { loadProjection, projectionReady, projectOutline } from "./projection";

// The game's properties on the map, client-side: each one a filled outline (its parcel's shape) when
// it's big enough on screen, else a dot at its parcel point, coloured for the viewer (colors.ts).
// `sync` diffs the game's properties by BBL: new ones are added, gone ones removed, a changed owner /
// health / foreclosure or selection only swaps symbols, and an outline that arrives later turns the
// dot into a shape. Nothing is rebuilt on a render that changed nothing.

// A shape smaller than this on screen (its longer side, in px) shows as a dot instead.
export const MIN_SHAPE_PX = 8;
// The home view around a single property (or a tight cluster) is at least this wide (metres).
const MIN_HOME_SIZE = 1500;

type Entry = {
  dot: Graphic;
  shape: Graphic | null; // null until the outline is known (and projected)
  size: number;          // the shape's longer side, Web Mercator metres (0 without one)
  color: MapColor;
  selected: boolean;
};

const rgba = (c: readonly number[], a: number) => [c[0]!, c[1]!, c[2]!, a];
const DOT_EDGE = [15, 17, 23, 0.9]; // --bg-page: a dark rim so dots read on any basemap tile

// One symbol per colour and selection (symbols are shared, never mutated).
const fills = new Map<string, SimpleFillSymbol>();
const markers = new Map<string, SimpleMarkerSymbol>();
function fillSymbol(color: MapColor, selected: boolean) {
  const key = `${color}:${selected}`;
  let s = fills.get(key);
  if (!s) {
    s = new SimpleFillSymbol({
      color: rgba(MAP_COLORS[color], 0.45),
      outline: selected ? { color: rgba(SELECTED_COLOR, 1), width: 2.5 } : { color: rgba(MAP_COLORS[color], 1), width: 1 },
    });
    fills.set(key, s);
  }
  return s;
}
function markerSymbol(color: MapColor, selected: boolean) {
  const key = `${color}:${selected}`;
  let s = markers.get(key);
  if (!s) {
    s = new SimpleMarkerSymbol({
      color: rgba(MAP_COLORS[color], 1),
      size: selected ? 13 : 9,
      outline: selected ? { color: rgba(SELECTED_COLOR, 1), width: 2.5 } : { color: DOT_EDGE, width: 1 },
    });
    markers.set(key, s);
  }
  return s;
}

export class PropertyLayer {
  // Shapes under dots; both hit-tested (bblOf).
  readonly shapes = new GraphicsLayer({ title: "Property outlines" });
  readonly dots = new GraphicsLayer({ title: "Property points" });
  private entries = new Map<number, Entry>();
  // Projected outlines by BBL: an outline never changes, so it's projected once per game.
  private outlines = new Map<number, Polygon | null>();
  private resolution = Infinity; // Web Mercator metres per pixel (the view's)
  private last: { properties: readonly Property[]; meId: string; selectedId: number | null } = { properties: [], meId: "", selectedId: null };
  private destroyed = false;

  constructor() {
    // Until the projection engine has loaded, outlines wait and properties show as dots.
    if (!projectionReady()) {
      loadProjection()
        .then(() => !this.destroyed && this.sync(this.last.properties, this.last.meId, this.last.selectedId))
        .catch((err) => console.error("Can't load the map projection: properties stay dots.", err));
    }
  }

  sync(properties: readonly Property[], meId: string, selectedId: number | null) {
    this.last = { properties, meId, selectedId };
    const seen = new Set<number>();
    const newDots: Graphic[] = [];
    const newShapes: Graphic[] = [];
    for (const p of properties) {
      const d = p.details;
      if (!d) continue; // no parcel yet (online, until it's fetched): nowhere to draw it
      seen.add(p.id);
      const color = propertyColor(p, meId);
      const selected = p.id === selectedId;
      let entry = this.entries.get(p.id);
      if (!entry) {
        const [x, y] = webMercatorUtils.lngLatToXY(d.Longitude, d.Latitude);
        const dot = new Graphic({
          geometry: new Point({ x, y, spatialReference: SpatialReference.WebMercator }),
          symbol: markerSymbol(color, selected),
          attributes: { bbl: p.id },
        });
        entry = { dot, shape: null, size: 0, color, selected };
        this.entries.set(p.id, entry);
        newDots.push(dot);
      } else if (entry.color !== color || entry.selected !== selected) {
        entry.color = color;
        entry.selected = selected;
        entry.dot.symbol = markerSymbol(color, selected);
        if (entry.shape) entry.shape.symbol = fillSymbol(color, selected);
      }
      // The outline: now, or once it arrives (a large parcel's comes after its event) and the
      // projection has loaded.
      if (!entry.shape && d.points && projectionReady()) {
        const outline = this.outline(p.id, d);
        if (outline?.extent) {
          entry.shape = new Graphic({ geometry: outline, symbol: fillSymbol(color, selected), attributes: { bbl: p.id } });
          entry.size = Math.max(outline.extent.width, outline.extent.height);
          newShapes.push(entry.shape);
        }
      }
      this.showFor(entry);
    }
    const goneDots: Graphic[] = [];
    const goneShapes: Graphic[] = [];
    for (const [bbl, entry] of this.entries) {
      if (seen.has(bbl)) continue;
      this.entries.delete(bbl);
      goneDots.push(entry.dot);
      if (entry.shape) goneShapes.push(entry.shape);
    }
    if (goneDots.length) this.dots.removeMany(goneDots);
    if (goneShapes.length) this.shapes.removeMany(goneShapes);
    if (newDots.length) this.dots.addMany(newDots);
    if (newShapes.length) this.shapes.addMany(newShapes);
  }

  // The view zoomed: each property shows as a shape or a dot depending on its size on screen.
  setResolution(resolution: number) {
    if (resolution === this.resolution) return;
    this.resolution = resolution;
    for (const entry of this.entries.values()) this.showFor(entry);
  }

  // The property a hit-tested graphic belongs to.
  static bblOf(graphic: Graphic): number | undefined {
    const bbl = graphic.attributes?.bbl;
    return typeof bbl === "number" ? bbl : undefined;
  }

  // Where Recenter goes: around my properties if I have any, else every property in the game.
  // Null when nothing is on the map yet.
  homeExtent(meId: string): Extent | null {
    const mine = this.last.properties.filter((p) => p.owned_by === meId && this.entries.has(p.id));
    const ids = (mine.length ? mine : this.last.properties).map((p) => p.id);
    let extent: Extent | null = null;
    for (const id of ids) {
      const part = this.extentOf(id);
      if (part) extent = extent ? extent.union(part) : part;
    }
    if (!extent) return null;
    // A single house would zoom in all the way: keep a neighbourhood around it.
    const { x, y } = extent.center!;
    const halfWidth = Math.max(extent.width, MIN_HOME_SIZE) / 2;
    const halfHeight = Math.max(extent.height, MIN_HOME_SIZE) / 2;
    return new Extent({ xmin: x - halfWidth, ymin: y - halfHeight, xmax: x + halfWidth, ymax: y + halfHeight, spatialReference: extent.spatialReference });
  }

  // Where a property is on the map (Web Mercator): its outline's extent (the projected outline,
  // cached by BBL), or a tiny extent at its point while it has no outline yet. Null when it isn't
  // on the map (no parcel yet, or not in the game). A copy: the caller may expand it.
  extentOf(bbl: number): Extent | null {
    const entry = this.entries.get(bbl);
    if (!entry) return null;
    return entry.shape?.geometry?.extent?.clone() ?? pointExtent(entry.dot.geometry as Point);
  }

  destroy() {
    this.destroyed = true;
    this.shapes.removeAll();
    this.dots.removeAll();
    this.entries.clear();
  }

  private outline(bbl: number, d: NonNullable<Property["details"]>): Polygon | null {
    if (!this.outlines.has(bbl)) this.outlines.set(bbl, projectOutline(d));
    return this.outlines.get(bbl) ?? null;
  }

  private showFor(entry: Entry) {
    const shape = entry.shape !== null && entry.size / this.resolution >= MIN_SHAPE_PX;
    if (entry.shape && entry.shape.visible !== shape) entry.shape.visible = shape;
    if (entry.dot.visible === shape) entry.dot.visible = !shape;
  }
}

// A point's extent, with a tiny size so a union and expand work on it.
function pointExtent(p: Point): Extent {
  return new Extent({ xmin: p.x - 1, ymin: p.y - 1, xmax: p.x + 1, ymax: p.y + 1, spatialReference: p.spatialReference });
}
