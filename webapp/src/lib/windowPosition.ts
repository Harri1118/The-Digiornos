// Where a floating window (DM, sitdown, auction, transfer, invite) may sit: pure math, used by useDraggable.

/** A window's box on screen, in viewport pixels (x, y = its top-left corner). */
export type WindowBox = { x: number; y: number; w: number; h: number };

/** The part of the viewport windows may use: below the site header, inside the viewport. */
export type WindowArea = { left: number; top: number; right: number; bottom: number };

/**
 * The top-left corner closest to `box` that keeps the whole window inside `area`. A window bigger
 * than the area keeps its top-left corner in it, so its title bar (the drag handle) stays reachable:
 * it can never end up above the area's top (under the header) or off its left edge.
 */
export function clampWindowPosition(box: WindowBox, area: WindowArea): { x: number; y: number } {
  return {
    x: Math.max(area.left, Math.min(box.x, area.right - box.w)),
    y: Math.max(area.top, Math.min(box.y, area.bottom - box.h)),
  };
}
