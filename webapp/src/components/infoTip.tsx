import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { Info } from "lucide-react";
import type { Tip } from "@/game/guide";

const WIDTH = 280; // px, matches .info-tip-bubble
const GAP = 6;

// An ⓘ button with a small explanation. Works with a mouse (hover), a keyboard (focus; Esc closes) and
// touch (tap toggles; tapping elsewhere closes). The text is always in the DOM (hidden while closed)
// and linked with aria-describedby, so screen readers announce it with the button.
export default function InfoTip({ tip, className }: { tip: Tip; className?: string }) {
    const id = useId();
    const button = useRef<HTMLButtonElement>(null);
    const bubble = useRef<HTMLSpanElement>(null);
    const [open, setOpen] = useState(false);
    const [pinned, setPinned] = useState(false); // opened by a click/tap: stays until closed
    const [pos, setPos] = useState<CSSProperties>({});

    // Fixed position beside the button, on the side with more room (so it never covers the ⓘ buttons
    // above or below: the right panel stacks them in a column), kept inside the viewport, so a
    // sidebar's overflow can't clip it.
    useLayoutEffect(() => {
        if (!open || !button.current || !bubble.current) return;
        const r = button.current.getBoundingClientRect();
        const vw = window.innerWidth, vh = window.innerHeight;
        const h = bubble.current.offsetHeight;
        const toLeft = r.left > vw - r.right;
        const left = toLeft ? Math.max(8, r.left - GAP - WIDTH) : Math.min(r.right + GAP, vw - WIDTH - 8);
        const top = Math.min(Math.max(8, r.top + r.height / 2 - h / 2), vh - h - 8);
        setPos({ left, top });
    }, [open]);

    useEffect(() => {
        if (!open) return;
        const close = () => { setOpen(false); setPinned(false); };
        const onKey = (e: KeyboardEvent) => {
            if (e.key !== "Escape") return;
            e.stopPropagation(); // close only the tip, not a modal under it
            close();
        };
        const onPointer = (e: PointerEvent) => {
            if (!button.current?.parentElement?.contains(e.target as Node)) close();
        };
        window.addEventListener("keydown", onKey, true);
        window.addEventListener("pointerdown", onPointer);
        return () => {
            window.removeEventListener("keydown", onKey, true);
            window.removeEventListener("pointerdown", onPointer);
        };
    }, [open]);

    return (
        <span
            className={`info-tip ${className ?? ""}`}
            onMouseEnter={() => setOpen(true)}
            onMouseLeave={() => !pinned && setOpen(false)}
        >
            <button
                ref={button}
                type="button"
                className="info-tip-btn"
                aria-label={`About ${tip.title}`}
                aria-describedby={id}
                aria-expanded={open}
                onFocus={() => setOpen(true)}
                onBlur={() => !pinned && setOpen(false)}
                onClick={() => {
                    setPinned(!pinned || !open);
                    setOpen(!pinned || !open);
                }}
            >
                <Info size={14} aria-hidden="true" />
            </button>
            <span ref={bubble} id={id} role="tooltip" className="info-tip-bubble" hidden={!open} style={pos}>
                <strong className="info-tip-title">{tip.title}</strong>
                {tip.lines.map((line) => (
                    <span key={line} className="info-tip-line">{line}</span>
                ))}
            </span>
        </span>
    );
}
