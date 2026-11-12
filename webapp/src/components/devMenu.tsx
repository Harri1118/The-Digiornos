import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Braces, ChevronDown, FlaskConical, House, RefreshCw, Repeat } from "lucide-react";
import { navigate } from "@/lib/navigation";
import type { GameContextValue } from "@/context/gameContext";
import { DEV_MARKET } from "@/game/devMarket";

// Dev games: the "DEV · no time limit" badge next to the title, as a dropdown with the dev-only
// header items (Menu, the market loop's switch and "Refresh market now", and the temporary
// Properties JSON). Closes on an outside click, Esc, or a pick; arrow keys move between items, and
// focus goes back to the button on Esc. "Refresh market now" is greyed out (aria-disabled, so arrow
// keys still reach it) until the game is in progress.
export default function DevMenu({ onPropertiesJson, market }: { onPropertiesJson: () => void; market: NonNullable<GameContextValue["devMarket"]> }) {
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const items = () => [...(wrapRef.current?.querySelectorAll<HTMLButtonElement>('[role^="menuitem"]') ?? [])];

  useEffect(() => {
    if (!open) return;
    const onPointer = (e: MouseEvent) => {
      if (!wrapRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onPointer);
    return () => document.removeEventListener("mousedown", onPointer);
  }, [open]);

  const close = (refocus: boolean) => {
    setOpen(false);
    if (refocus) buttonRef.current?.focus();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      e.preventDefault();
      return close(true);
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    if (!open) {
      setOpen(true);
      requestAnimationFrame(() => items()[e.key === "ArrowUp" ? items().length - 1 : 0]?.focus());
      return;
    }
    const list = items();
    const i = list.indexOf(document.activeElement as HTMLButtonElement);
    list[(i + (e.key === "ArrowDown" ? 1 : -1) + list.length) % list.length]?.focus();
  };

  const pick = (run: () => void) => {
    close(false);
    run();
  };

  return (
    <div className="dev-menu" ref={wrapRef} onKeyDown={onKeyDown}>
      <button
        ref={buttonRef}
        type="button"
        className="dev-menu-button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls="dev-menu-list"
        title="Dev game: no time limit (ends only when you flip)"
        onClick={() => setOpen((o) => !o)}
      >
        <FlaskConical size={14} aria-hidden="true" /> DEV · no time limit
        <ChevronDown size={14} className={`dev-menu-chevron ${open ? "is-open" : ""}`} aria-hidden="true" />
      </button>
      {open && (
        <div className="dev-menu-list" id="dev-menu-list" role="menu" aria-label="Dev game">
          <button type="button" role="menuitem" className="dev-menu-item" onClick={() => pick(() => navigate("/"))}>
            <House size={15} aria-hidden="true" /> Menu
          </button>
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={market.on}
            className="dev-menu-item"
            title={`New listings every ${DEV_MARKET.TICK_MS / 1000} s while the game is in progress`}
            onClick={() => pick(() => market.setOn(!market.on))}
          >
            <Repeat size={15} aria-hidden="true" /> Market loop: {market.on ? "on" : "off"}
          </button>
          <button
            type="button"
            role="menuitem"
            className="dev-menu-item"
            aria-disabled={!market.canTick}
            title={market.canTick ? "Run one market tick now" : "The game isn't in progress"}
            onClick={() => market.canTick && pick(market.refresh)}
          >
            <RefreshCw size={15} aria-hidden="true" /> Refresh market now
          </button>
          {/* TEMPORARY: the property objects as JSON, until the map shows the parcels */}
          <button type="button" role="menuitem" className="dev-menu-item" onClick={() => pick(onPropertiesJson)}>
            <Braces size={15} aria-hidden="true" /> Properties JSON
          </button>
        </div>
      )}
    </div>
  );
}
