import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GameContext, type GameContextValue } from "@/context/gameContext";
import { loadProperties, type Property } from "@/entities/property/property";
import PropertiesJson from "./propertiesJson";

const render = (debugProperties: unknown[], mode: "dev" | "online") =>
  renderToStaticMarkup(
    <GameContext.Provider value={{ debugProperties, mode } as unknown as GameContextValue}>
      <PropertiesJson />
    </GameContext.Provider>,
  );

// What the <pre> shows, parsed back (React escapes the quotes).
const shown = (html: string) =>
  JSON.parse(html.match(/<pre[^>]*>([\s\S]*)<\/pre>/)![1]!.replaceAll("&quot;", '"').replaceAll("&amp;", "&").replaceAll("&#x27;", "'"));

test("online: the whole Property, its game state and every parcel field (the outline too)", () => {
  const property: Property = {
    id: 4002150015, game_id: "g1", address: "41-29 38 STREET", owned_by: null, worth: 11_800, status_health: "Intact" as Property["status_health"],
    details: {
      BBL: 4002150015, BoroCode: 4, Borough: "QN", Address: "41-29 38 STREET", ZipCode: 11101,
      AssessTot: 70_800, AssessLand: 21_000, ExemptTot: 0, curmkttot: 1_180_000, curtaxclass: "1",
      Latitude: 40.75, Longitude: -73.92, XCoord: 1003456, YCoord: 213456, Shape_Area: 2500,
      LandUse: "01", BldgClass: "A1", NumFloors: 2, UnitsRes: 1, YearBuilt: 1931, PropertyType: "One & two family homes", PropertyTypeSource: "landuse",
      shape_type: 5, bbox_xmin: 1, bbox_ymin: 2, bbox_xmax: 3, bbox_ymax: 4, num_parts: 1, num_points: 2,
      parts: [0], points: [[1, 2], [3, 4]],
    },
    listed_at: "2026-11-11T10:05:00Z", vested: 0, apy: 0, burns: 0, foreclosed: false, on_auction: false,
  };
  const html = render([property], "online");
  expect(html).toContain("1 properties · server game state + parcel details");
  expect(shown(html)).toEqual([property]);
});

test("dev: the local properties as they are, the whole parcel included", () => {
  const props = loadProperties("me", [{ id: "bot", name: "Bot" }]);
  const json = shown(render(props, "dev"));
  expect(json).toHaveLength(props.length);
  expect(json).toEqual(JSON.parse(JSON.stringify(props)));
  expect(json[0].details.points.length).toBeGreaterThan(3);
  expect(json[0].details.PropertyType).toBe(props[0]!.details!.PropertyType);
});
