import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import AiBadge from "./aiBadge";
import BotBadge from "./botBadge";
import { debtLimitText, durationText } from "@/game/guide";
import { BURN_MARKUP, INVEST_RETURN, INVEST_STEP, SELL_MARKUP, TRADE_COOLDOWN_SECONDS } from "@/game/rules";

// The first-game walkthrough: a few coach marks over the game screen. Each step can spotlight a part
// of the page (a CSS selector) and puts its card beside it; a missing target (a collapsed sidebar)
// just shows the card in the middle. A modal dialog: focus stays in the card, Esc skips, ←/→ move.

type Place = "center" | "over" | "right" | "left" | "below";
export type GuideStep = { title: string; body: ReactNode; target?: string; place: Place };

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// `debtLimitSeconds`: the server's limit online (penalties), null in dev games.
export function guideSteps(online: boolean, debtLimitSeconds: number | null): GuideStep[] {
    return [
        {
            title: "Welcome to The DiGiornos",
            place: "center",
            body: (
                <>
                    <p>You play a mob character trading real New York properties against other players.</p>
                    <ul className="guide-list">
                        <li><strong>Goal:</strong> the highest net worth (cash + the worth of your properties) when time runs out.{!online && " Dev games have no time limit."}</li>
                        <li><strong>Don't flip:</strong> Flip leaves the game for good.</li>
                        <li><strong>Stay out of debt:</strong> below $0 for longer than {debtLimitText(online ? debtLimitSeconds : null)} and you're out.</li>
                    </ul>
                </>
            ),
        },
        {
            title: "The map",
            target: ".map-wrapper",
            place: "over",
            body: (
                <>
                    <p>Every property in the game is on the map. Click one to select it.</p>
                    <ul className="guide-legend">
                        <li><span className="guide-swatch is-mine" aria-hidden="true" /> Green: yours</li>
                        <li><span className="guide-swatch is-theirs" aria-hidden="true" /> Blue: another player's</li>
                        <li><span className="guide-swatch is-unowned" aria-hidden="true" /> Gray: on the market (or foreclosed)</li>
                        <li><span className="guide-swatch is-burnt" aria-hidden="true" /> Red: burnt, whoever owns it</li>
                    </ul>
                </>
            ),
        },
        {
            title: "You: the left panel",
            target: ".sidebar-left",
            place: "right",
            body: (
                <ul className="guide-list">
                    <li><strong>Balance</strong>: your cash{online && ", with the next tax and upkeep bill under it"}.</li>
                    <li><strong>My properties</strong>, <strong>Wishlist</strong> (star a listing to keep an eye on it) and <strong>On the market</strong>: click a row to fly to it.</li>
                    <li>The <span className="guide-info-mark" aria-hidden="true">i</span> buttons explain income, tax and debt.</li>
                </ul>
            ),
        },
        {
            title: "Actions: the right panel",
            target: ".sidebar-right",
            place: "left",
            body: (
                <ul className="guide-list">
                    <li><strong>Buy</strong> a listing for its worth.</li>
                    <li><strong>Invest</strong> {usd(INVEST_STEP)} to add {usd(INVEST_STEP * INVEST_RETURN)} of worth (repairs a burnt one).</li>
                    <li><strong>Sell</strong> for {SELL_MARKUP}× worth, or <strong>Burn</strong> it for {BURN_MARKUP}× in insurance (once while you own it).</li>
                    <li><strong>Auction</strong> it or <strong>Transfer</strong> it to another player.</li>
                    {online && <li>Buys and sells share a {durationText(TRADE_COOLDOWN_SECONDS)} cooldown.</li>}
                    <li>Every action has an <span className="guide-info-mark" aria-hidden="true">i</span> with the details.</li>
                </ul>
            ),
        },
        {
            title: "Talk and scheme (optional)",
            target: ".sidebar-left",
            place: "right",
            body: (
                <>
                    <p>Nothing social is required, but it can pay. Under <strong>Opponents</strong> and <strong>Crew</strong>:</p>
                    <ul className="guide-list">
                        <li><strong>DMs</strong>: pitch a deal, a loan or a threat to one player.</li>
                        <li><strong>Sitdowns</strong>: a group chat to settle a dispute or split territory.</li>
                        <li><strong>Crews</strong>: found one (you're the Capo) and invite players to back each other.</li>
                    </ul>
                </>
            ),
        },
        {
            title: "Who you're playing",
            target: ".site-help-btn",
            place: "below",
            body: (
                <>
                    <ul className="guide-list">
                        <li><BotBadge /> a built-in bot: plays by the same rules on simple logic, answers with stock lines, can't negotiate.</li>
                        <li><AiBadge /> an AI agent playing a character: it talks, deals and schemes like a player.</li>
                        <li>No badge: a person.</li>
                    </ul>
                    <p>Open this guide again any time with <strong>How to play</strong>.</p>
                </>
            ),
        },
    ];
}

const CARD_WIDTH = 360;
const MARGIN = 16;

// Where the card goes for a step, from its target's box (null: centred).
function cardStyle(rect: DOMRect | null, place: Place): CSSProperties {
    if (!rect || place === "center") return {};
    const vw = window.innerWidth, vh = window.innerHeight;
    if (vw < CARD_WIDTH * 2) return {};
    const left = (x: number) => Math.min(Math.max(MARGIN, x), vw - CARD_WIDTH - MARGIN);
    if (place === "over") return { left: left(rect.left + rect.width / 2 - CARD_WIDTH / 2), top: rect.top + Math.max(MARGIN, rect.height / 2 - 140), transform: "none" };
    if (place === "below") return { left: left(rect.right - CARD_WIDTH), top: rect.bottom + MARGIN, transform: "none" };
    const top = Math.min(rect.top + 40, vh - 360);
    if (place === "right" && rect.right + MARGIN + CARD_WIDTH < vw) return { left: rect.right + MARGIN, top, transform: "none" };
    if (place === "left" && rect.left - MARGIN - CARD_WIDTH > 0) return { left: rect.left - MARGIN - CARD_WIDTH, top, transform: "none" };
    return {};
}

// The spotlight: the target plus a 4 px ring, kept inside the viewport (the sidebars touch its edges).
function spotlightBox(r: DOMRect): CSSProperties {
    const left = Math.max(2, r.left - 4), top = Math.max(2, r.top - 4);
    const right = Math.min(window.innerWidth - 2, r.right + 4), bottom = Math.min(window.innerHeight - 2, r.bottom + 4);
    return { left, top, width: right - left, height: bottom - top };
}

type Props = { steps: GuideStep[]; step: number; onStep: (step: number) => void; onClose: () => void };

export default function Walkthrough({ steps, step, onStep, onClose }: Props) {
    const card = useRef<HTMLDivElement>(null);
    const current = steps[step]!;
    const last = step === steps.length - 1;
    const [rect, setRect] = useState<DOMRect | null>(null);

    // The target's box, now and whenever the window resizes.
    useLayoutEffect(() => {
        const measure = () => {
            const el = current.target ? document.querySelector(current.target) : null;
            const r = el?.getBoundingClientRect();
            setRect(r && r.width > 0 && r.height > 0 ? r : null);
        };
        measure();
        window.addEventListener("resize", measure);
        return () => window.removeEventListener("resize", measure);
    }, [current.target]);

    // Focus the card's main button on every step; give focus back to where it was on close.
    useEffect(() => {
        const before = document.activeElement as HTMLElement | null;
        return () => before?.focus?.();
    }, []);
    useEffect(() => {
        card.current?.querySelector<HTMLElement>(".guide-next")?.focus();
    }, [step]);

    const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
        if (e.key === "Escape") {
            e.stopPropagation();
            onClose();
        } else if (e.key === "ArrowRight" && !last) {
            onStep(step + 1);
        } else if (e.key === "ArrowLeft" && step > 0) {
            onStep(step - 1);
        } else if (e.key === "Tab") {
            // Focus trap: Tab and Shift+Tab cycle through the card's controls.
            const items = [...(card.current?.querySelectorAll<HTMLElement>("button:not([disabled])") ?? [])];
            const first = items[0], end = items.at(-1);
            if (e.shiftKey && document.activeElement === first) { e.preventDefault(); end?.focus(); }
            else if (!e.shiftKey && document.activeElement === end) { e.preventDefault(); first?.focus(); }
        }
    };

    const titleId = "guide-title";
    return (
        // A click on the dimmed page does nothing and keeps focus in the card (so Esc and the arrows still work).
        <div className="guide" onKeyDown={onKeyDown} onMouseDown={(e) => !card.current?.contains(e.target as Node) && e.preventDefault()}>
            {rect ? (
                <div key="spotlight" className="guide-spotlight" aria-hidden="true" style={spotlightBox(rect)} />
            ) : (
                <div key="backdrop" className="guide-backdrop" aria-hidden="true" />
            )}
            <div ref={card} className="guide-card" role="dialog" aria-modal="true" aria-labelledby={titleId} style={cardStyle(rect, current.place)}>
                <p className="guide-progress">Step {step + 1} of {steps.length}</p>
                <h2 id={titleId} className="guide-title">{current.title}</h2>
                <div className="guide-body">{current.body}</div>
                <div className="guide-actions">
                    <button type="button" className="guide-btn guide-skip" onClick={onClose}>
                        {last ? "Close" : "Skip"}
                    </button>
                    <span className="guide-nav">
                        <button type="button" className="guide-btn" onClick={() => onStep(step - 1)} disabled={step === 0}>
                            Back
                        </button>
                        <button type="button" className="guide-btn guide-next" onClick={() => (last ? onClose() : onStep(step + 1))}>
                            {last ? "Let's play" : "Next"}
                        </button>
                    </span>
                </div>
            </div>
        </div>
    );
}
