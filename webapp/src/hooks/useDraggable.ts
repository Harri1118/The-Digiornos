import { useRef, useState, type PointerEvent as ReactPointerEvent } from "react";

const clamp = (n: number, min: number, max: number) => Math.min(Math.max(n, min), max);

/**
 * Lets the user drag an element around the screen by a handle.
 * Put `ref` + `style` on the element that moves and `onPointerDown` on the handle
 * (which can be the element itself). Presses on buttons, inputs, labels and links
 * inside the handle are ignored so they keep working. The element stays fully on screen.
 */
export function useDraggable<T extends HTMLElement>() {
    const ref = useRef<T>(null);
    const [offset, setOffset] = useState({ x: 0, y: 0 });

    const onPointerDown = (e: ReactPointerEvent) => {
        if (e.button !== 0) return;
        if ((e.target as HTMLElement).closest("button, input, textarea, select, label, a")) return;
        const el = ref.current;
        if (!el) return;
        e.preventDefault(); // no text selection while dragging

        const rect = el.getBoundingClientRect();
        const start = { pointerX: e.clientX, pointerY: e.clientY, x: offset.x, y: offset.y };
        // Offsets at which the element would touch each edge of the viewport.
        const bounds = {
            minX: start.x - rect.left,
            maxX: start.x + (window.innerWidth - rect.right),
            minY: start.y - rect.top,
            maxY: start.y + (window.innerHeight - rect.bottom),
        };

        const onMove = (ev: PointerEvent) =>
            setOffset({
                x: clamp(start.x + ev.clientX - start.pointerX, bounds.minX, bounds.maxX),
                y: clamp(start.y + ev.clientY - start.pointerY, bounds.minY, bounds.maxY),
            });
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
