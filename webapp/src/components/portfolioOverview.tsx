import { useState } from "react";
import type { Player } from "@/entities/player/player";
import { useProperties } from "@/context/propertiesContext";

// Placeholder figures until real portfolio analytics exist.
const ALLOCATION = [
    { label: "Core Residential", share: 0.32, color: "var(--series-1)" },
    { label: "Value-Add Multifamily", share: 0.22, color: "var(--series-2)" },
    { label: "Short-Term Rentals", share: 0.16, color: "var(--series-3)" },
    { label: "Opportunistic Flips", share: 0.12, color: "var(--series-4)" },
    { label: "Commercial / Mixed-Use", share: 0.1, color: "var(--series-5)" },
    { label: "Land Banking", share: 0.08, color: "var(--series-6)" },
];
const CAP_RATE = 0.068;
const LTV = 0.62;
const DSCR = 1.38;
const IRR = 0.142;

const RADIUS = 70;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
const GAP = 2; // surface gap between slices

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const pct = (n: number, digits = 0) => `${(n * 100).toFixed(digits)}%`;

export default function PortfolioOverview({ player }: { player: Player }) {
    const [hovered, setHovered] = useState<number | null>(null);

    const owned = useProperties().propertiesOf(player.id);
    const worth = owned.reduce((sum, p) => sum + p.worth, 0);
    const noi = worth * CAP_RATE;
    const equity = worth * (1 - LTV);
    const annualCashFlow = noi - noi / DSCR;

    const kpis = [
        { label: "Net operating income", value: `${formatUSD(noi)}/yr`, hint: "Trailing-12, pre-debt service" },
        { label: "Cap rate", value: pct(CAP_RATE, 1), hint: "Above 6.5% underwriting floor" },
        { label: "Cash-on-cash", value: pct(annualCashFlow / equity, 1), hint: "Levered yield on equity" },
        { label: "Monthly cash flow", value: `+${formatUSD(annualCashFlow / 12)}`, hint: "After debt service" },
        { label: "Loan-to-value", value: pct(LTV), hint: "Blended across the stack" },
        { label: "DSCR", value: `${DSCR.toFixed(2)}x`, hint: "Covenant minimum 1.25x" },
        { label: "Equity position", value: formatUSD(equity), hint: "Mark-to-market, unrealized" },
        { label: "Projected IRR", value: pct(IRR, 1), hint: "5-yr hold, 5.5% exit cap" },
    ];

    let start = 0;
    const slices = ALLOCATION.map((a) => {
        const length = a.share * CIRCUMFERENCE;
        const slice = { ...a, length, start };
        start += length;
        return slice;
    });
    const active = hovered === null ? null : slices[hovered];

    return (
        <div className="portfolio">
            <header className="portfolio-header">
                <h2 className="portfolio-title">Portfolio overview</h2>
                <p className="portfolio-subtitle">
                    {player.name} · {owned.length} properties
                </p>
            </header>

            <div className="portfolio-allocation">
                <div className="portfolio-donut">
                    <svg viewBox="0 0 200 200" role="img" aria-label="Portfolio allocation by strategy">
                        <g transform="rotate(-90 100 100)">
                            {slices.map((s, i) => (
                                <circle
                                    key={s.label}
                                    className="portfolio-slice"
                                    cx="100"
                                    cy="100"
                                    r={RADIUS}
                                    stroke={s.color}
                                    strokeDasharray={`${s.length - GAP} ${CIRCUMFERENCE - s.length + GAP}`}
                                    strokeDashoffset={-s.start}
                                    opacity={hovered === null || hovered === i ? 1 : 0.3}
                                    onMouseEnter={() => setHovered(i)}
                                    onMouseLeave={() => setHovered(null)}
                                />
                            ))}
                        </g>
                    </svg>
                    <div className="portfolio-donut-center" aria-live="polite">
                        <span className="portfolio-donut-label">{active ? active.label : "Total value"}</span>
                        <span className="portfolio-donut-value">{formatUSD(active ? worth * active.share : worth)}</span>
                        {active && <span className="portfolio-donut-share">{pct(active.share)} of portfolio</span>}
                    </div>
                </div>

                <ul className="portfolio-legend">
                    {slices.map((s, i) => (
                        <li
                            key={s.label}
                            className={`portfolio-legend-row ${hovered === i ? "is-active" : ""}`}
                            onMouseEnter={() => setHovered(i)}
                            onMouseLeave={() => setHovered(null)}
                        >
                            <span className="portfolio-legend-swatch" style={{ background: s.color }} aria-hidden="true" />
                            <span className="portfolio-legend-label">{s.label}</span>
                            <span className="portfolio-legend-share">{pct(s.share)}</span>
                            <span className="portfolio-legend-amount">{formatUSD(worth * s.share)}</span>
                        </li>
                    ))}
                </ul>
            </div>

            <h3 className="panel-section-label">Key metrics</h3>
            <dl className="portfolio-kpis">
                {kpis.map((k) => (
                    <div key={k.label} className="portfolio-kpi">
                        <dt>{k.label}</dt>
                        <dd className="portfolio-kpi-value">{k.value}</dd>
                        <dd className="portfolio-kpi-hint">{k.hint}</dd>
                    </div>
                ))}
            </dl>

            <p className="portfolio-footnote">Illustrative figures for the game. Not investment advice.</p>
        </div>
    );
}
