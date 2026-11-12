import { HEALTH, type Property } from "@/entities/property/property";

// The map's property colours, from the viewer's side. ArcGIS symbols need RGB numbers, so they're
// defined here, once: the same colours as index.css's :root tokens named next to them.
export type MapColor = "mine" | "theirs" | "unowned" | "destroyed";

export const MAP_COLORS: Record<MapColor, readonly [number, number, number]> = {
  mine: [34, 197, 94],       // green: --nearby-ring #22c55e
  theirs: [59, 130, 246],    // blue: --buy-glow rgb(59, 130, 246)
  unowned: [156, 163, 175],  // gray: --text-muted #9ca3af
  destroyed: [239, 83, 80],  // red: --pin #ef5350
};
// The selected property's outline: amber stands apart from all four.
export const SELECTED_COLOR: readonly [number, number, number] = [251, 191, 36]; // --auction-text #fbbf24

// Which colour a property is for the player `meId`. Foreclosed (the bank's, off the market for good)
// is gray even though it's always burnt: foreclosure only happens on a burn. Otherwise burnt is red,
// whoever owns it; then mine green, someone else's blue, unowned gray.
export function propertyColor(p: Pick<Property, "owned_by" | "status_health" | "foreclosed">, meId: string): MapColor {
  if (p.foreclosed) return "unowned";
  if (p.status_health === HEALTH.DISREPAIR) return "destroyed";
  if (p.owned_by === null) return "unowned";
  return p.owned_by === meId ? "mine" : "theirs";
}
