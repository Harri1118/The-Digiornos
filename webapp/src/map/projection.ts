import * as projectOperator from "@arcgis/core/geometry/operators/projectOperator";
import Polygon from "@arcgis/core/geometry/Polygon";
import SpatialReference from "@arcgis/core/geometry/SpatialReference";
import type { PropertyDetails } from "@/entities/property/property";

// Parcel outlines come in NY State Plane Long Island (EPSG:2263, US feet); the map is Web Mercator.
// ArcGIS's own projection engine converts them, loaded once (a WASM module, ~150 ms).
export const STATE_PLANE_LONG_ISLAND = 2263;

let loading: Promise<void> | null = null;
export const loadProjection = () => (loading ??= projectOperator.projectLoad());
export const projectionReady = () => projectOperator.projectIsLoaded();

// The outline's rings: `parts` says where each ring starts in `points` (several parts: a
// multi-polygon, or a lot with a hole). Rings keep the shapefile order, which is ArcGIS's too:
// clockwise outer rings, counter-clockwise holes. Null without an outline (not sent yet, or none).
export function outlineRings(d: Pick<PropertyDetails, "parts" | "points">): [number, number][][] | null {
  const points = d.points;
  if (!points?.length) return null;
  const starts = d.parts?.length ? d.parts : [0];
  const rings = starts.map((start, i) => points.slice(start, starts[i + 1] ?? points.length)).filter((r) => r.length >= 3);
  return rings.length ? rings : null;
}

// The parcel's outline in Web Mercator, or null if it has none. The projection must be loaded.
export function projectOutline(d: Pick<PropertyDetails, "parts" | "points">): Polygon | null {
  const rings = outlineRings(d);
  if (!rings) return null;
  const polygon = new Polygon({ rings, spatialReference: { wkid: STATE_PLANE_LONG_ISLAND } });
  return (projectOperator.projectExecute(polygon, SpatialReference.WebMercator) as Polygon | null | undefined) ?? null;
}
