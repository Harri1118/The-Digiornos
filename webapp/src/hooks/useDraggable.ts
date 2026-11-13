import { useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { clampWindowPosition, type WindowArea } from "@/lib/windowPosition";

type Offset = { x: number; y: number };

/** Where windows may sit: the viewport below the site header (the whole viewport on pages without one). */
function visibleArea(): WindowArea {
  const header = document.querySelector(".site-header")?.getBoundingClientRect();
  return { left: 0, top: Math.max(0, header?.bottom ?? 0), right: window.innerWidth, bottom: window.innerHeight };
}

/**
 * Lets the user drag an element around the screen by a handle.
 * Put `ref` + `style` on the element that moves and `onPointerDown` on the handle
 * (which can be the element itself). Presses on buttons, inputs, labels and links
 * inside the handle are ignored so they keep working.
 *
 * The element stays fully on screen below the site header (`clampWindowPosition`): while dragging,
 * when it opens or is shown, when the viewport or header resizes, and when its own size changes
 * (content growing, un-minimizing). Too big to fit, its top-left corner stays in view, so the
 * title bar can always be grabbed.
 */
export function useDraggable<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [offset, setOffset] = useState<Offset>({ x: 0, y: 0 });
  // The offset the DOM currently shows (what getBoundingClientRect measures).
  const shown = useRef(offset);
  useLayoutEffect(() => {
    shown.current = offset;
  }, [offset]);

  // The offset closest to `want` that keeps the element in the visible area.
  const fit = (want: Offset): Offset => {
    const el = ref.current;
    if (!el) return want;
    const rect = el.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return want; // hidden: nothing to keep in view
    const baseX = rect.left - shown.current.x;
    const baseY = rect.top - shown.current.y;
    const pos = clampWindowPosition({ x: baseX + want.x, y: baseY + want.y, w: rect.width, h: rect.height }, visibleArea());
    return { x: pos.x - baseX, y: pos.y - baseY };
  };
  const fitRef = useRef(fit);
  fitRef.current = fit;

  // Snap back into view on open/show, on viewport or header resize, when the element resizes, and when
  // what it's positioned in resizes (a sidebar opening moves the map, and the windows docked in it).
  useLayoutEffect(() => {
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => refit());
    const refit = () => {
      // offsetParent is null while hidden, so collect the containers on every pass (re-observing is a no-op).
      for (let p = ref.current?.offsetParent; p; p = (p as HTMLElement).offsetParent) observer?.observe(p);
      const next = fitRef.current(shown.current);
      if (next.x !== shown.current.x || next.y !== shown.current.y) setOffset(next);
    };
    refit();
    window.addEventListener("resize", refit);
    if (ref.current) observer?.observe(ref.current);
    const header = document.querySelector(".site-header");
    if (header) observer?.observe(header);
    return () => {
      window.removeEventListener("resize", refit);
      observer?.disconnect();
    };
  }, []);

  const onPointerDown = (e: ReactPointerEvent) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest("button, input, textarea, select, label, a")) return;
    if (!ref.current) return;
    e.preventDefault(); // no text selection while dragging

    const start = { pointerX: e.clientX, pointerY: e.clientY, x: offset.x, y: offset.y };
    const onMove = (ev: PointerEvent) =>
      setOffset(fit({ x: start.x + ev.clientX - start.pointerX, y: start.y + ev.clientY - start.pointerY }));
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  };

  return { ref, style: { transform: `translate(${offset.x}px, ${offset.y}px)` }, onPointerDown };
}
