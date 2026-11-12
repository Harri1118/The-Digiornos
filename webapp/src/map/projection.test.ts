import { beforeAll, describe, expect, test } from "bun:test";
import Point from "@arcgis/core/geometry/Point";
import SpatialReference from "@arcgis/core/geometry/SpatialReference";
import * as containsOperator from "@arcgis/core/geometry/operators/containsOperator";
import * as projectOperator from "@arcgis/core/geometry/operators/projectOperator";
import * as webMercatorUtils from "@arcgis/core/geometry/support/webMercatorUtils";
import { loadProjection, outlineRings, projectOutline, STATE_PLANE_LONG_ISLAND } from "./projection";
import PARCELS from "./testParcels.json";

// testParcels.json: 16 real parcels from the parcel API (2026-11-11): 2 per borough, 3 lots in several
// pieces, 3 with a hole (a counter-clockwise ring). Only ones whose own State Plane point (XCoord,
// YCoord) is inside their outline, 10+ ft from its edges: for ~38% of multi-part lots PLUTO's point
// is outside every piece (in the source data, before any projection), so they can't test this.
type TestParcel = (typeof PARCELS)[number] & { parts: number[]; points: [number, number][] };
const parcels = PARCELS as TestParcel[];

beforeAll(() => loadProjection());

describe("outlineRings", () => {
  test("parts split points into rings; no outline → null", () => {
    const points: [number, number][] = [[0, 0], [0, 1], [1, 1], [0, 0], [5, 5], [5, 6], [6, 6], [5, 5]];
    expect(outlineRings({ parts: [0, 4], points })).toEqual([points.slice(0, 4), points.slice(4)]);
    expect(outlineRings({ parts: null, points: points.slice(0, 4) })).toEqual([points.slice(0, 4)]);
    expect(outlineRings({ parts: null, points: null })).toBeNull();
    expect(outlineRings({ parts: [0], points: [] })).toBeNull();
  });

  test("the fixture has multi-polygons and holes", () => {
    expect(parcels.filter((p) => p.parts.length > 1).length).toBeGreaterThanOrEqual(6);
  });
});

describe("EPSG:2263 → Web Mercator (ArcGIS projectOperator)", () => {
  test("each parcel's Latitude/Longitude falls inside its projected outline", () => {
    for (const p of parcels) {
      const polygon = projectOutline(p)!;
      expect(polygon.spatialReference.isWebMercator).toBe(true);
      expect(polygon.rings).toHaveLength(p.parts.length); // every piece and hole kept
      const [x, y] = webMercatorUtils.lngLatToXY(p.Longitude, p.Latitude);
      const point = new Point({ x, y, spatialReference: SpatialReference.WebMercator });
      expect({ bbl: p.BBL, inside: containsOperator.containsExecute(polygon, point) }).toEqual({ bbl: p.BBL, inside: true });
    }
  });

  test("a parcel's State Plane point lands within 3 m of its Latitude/Longitude", () => {
    for (const p of parcels) {
      const projected = projectOperator.projectExecute(
        new Point({ x: p.XCoord, y: p.YCoord, spatialReference: { wkid: STATE_PLANE_LONG_ISLAND } }),
        SpatialReference.WGS84,
      ) as Point;
      const metres = Math.hypot((projected.longitude! - p.Longitude) * 84_400, (projected.latitude! - p.Latitude) * 111_000);
      expect({ bbl: p.BBL, close: metres < 3 }).toEqual({ bbl: p.BBL, close: true });
    }
  });
});
