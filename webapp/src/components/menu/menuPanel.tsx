import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";
import { X } from "lucide-react";

// A panel on the menu page (New game, Settings): a titled section with a close button. Takes focus
// when it opens (its heading) so keyboard and screen-reader users land in it; Esc closes it.
export default function MenuPanel({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const headingRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => headingRef.current?.focus(), []);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    onClose();
  };

  return (
    <section id="menu-panel" className="menu-panel" aria-labelledby="menu-panel-title" onKeyDown={onKeyDown}>
      <header className="menu-panel-header">
        <h2 id="menu-panel-title" className="menu-panel-title" ref={headingRef} tabIndex={-1}>
          {title}
        </h2>
        <button type="button" className="icon-btn" onClick={onClose} aria-label={`Close ${title.toLowerCase()}`} title="Close">
          <X size={18} aria-hidden="true" />
        </button>
      </header>
      {children}
    </section>
  );
}
