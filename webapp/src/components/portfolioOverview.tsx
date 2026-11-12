import { useState } from "react";
import type { Player } from "@/entities/player/player";
import { useGame } from "@/context/gameContext";
import { useOnline } from "@/online/onlineContext";
import { INCOME_INTERVAL_SECONDS, JAIL_FROM_FORECLOSURE } from "@/game/rules";
import { byPropertyType, netPerGameHour, ordinal, summarize } from "@/game/portfolio";

const RADIUS = 70;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
const GAP = 2; // surface gap between slices

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const signedUSD = (n: number) => (n > 0 ? `+${formatUSD(n)}` : formatUSD(n));
const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

// My portfolio (the left panel's Portfolio tile), live from the game: worth by parcel property type, and
// what the rules make of it (game/portfolio.ts). Online, tax + upkeep come from the server's penalties.
export default function PortfolioOverview({ player }: { player: Player }) {
    const [hovered, setHovered] = useState<number | null>(null);
    const { mode, players, properties, propertiesOf, finalStandings } = useGame();
    const online = useOnline();

    const owned = propertiesOf(player.id);
    const s = summarize(player, players, properties, finalStandings);
    const types = byPropertyType(owned);
    const penalties = online?.penalties ?? null;

    const kpis: { label: string; value: string; hint: string }[] = [
        { label: "Net worth", value: formatUSD(s.netWorth), hint: "Cash + property value" },
        { label: "Cash", value: formatUSD(s.cash), hint: s.cash < 0 ? "In debt" : "On hand" },
        mode === "online"
            ? { label: "Income", value: signedUSD(s.incomePerTick), hint: `Every ${INCOME_INTERVAL_SECONDS} s: 1% of worth, none while burnt` }
            : { label: "Income", value: "—", hint: "Online games only" },
    ];
    if (penalties) {
        const bill = penalties.my_next_tax + penalties.my_next_upkeep;
        kpis.push({
            label: "Next tax + upkeep",
            value: formatUSD(bill),
            hint: `Hour ${penalties.next_charge_hour}: ${formatUSD(penalties.my_next_tax)} tax + ${formatUSD(penalties.my_next_upkeep)} upkeep`,
        });
    }
    if (penalties && online) {
        const net = netPerGameHour(s.incomePerTick, online.secondsPerGameHour, penalties.my_next_tax, penalties.my_next_upkeep);
        const minutes = Math.round(online.secondsPerGameHour / 60);
        kpis.push({ label: "Net cash flow", value: signedUSD(net), hint: `Per game hour (${minutes} min): income − tax − upkeep` });
    }
    kpis.push(
        { label: "Sale value", value: formatUSD(s.saleValue), hint: "Selling everything now" },
        { label: "Insurance value", value: formatUSD(s.insuranceValue), hint: "Burning every unburnt one" },
        { label: "Invested", value: formatUSD(s.invested), hint: "Put into renovations" },
        { label: "Burnt", value: String(s.burnt), hint: `Of ${plural(s.properties, "property", "properties")}` },
        { label: "Foreclosures", value: String(s.foreclosures), hint: `Jail risk from ${JAIL_FROM_FORECLOSURE}` },
        { label: "Rank", value: s.rank ? `${ordinal(s.rank)} of ${s.of}` : "—", hint: "By net worth" },
    );

    let start = 0;
    const slices = types.map((t) => {
        const length = t.share * CIRCUMFERENCE;
        const slice = { ...t, length, start };
        start += length;
        return slice;
    });
    const active = hovered === null ? null : slices[hovered];

    return (
        <div className="portfolio">
            <header className="portfolio-header">
                <h2 className="portfolio-title">Portfolio overview</h2>
                <p className="portfolio-subtitle">
                    {player.name} · {plural(owned.length, "property", "properties")}
                </p>
            </header>

            {slices.length === 0 ? (
                <p className="portfolio-empty">You don't own any properties yet.</p>
            ) : (
                <div className="portfolio-allocation">
                    <div className="portfolio-donut">
                        <svg viewBox="0 0 200 200" role="img" aria-label="Portfolio by property type">
                            <g transform="rotate(-90 100 100)">
                                {slices.map((sl, i) => (
                                    <circle
                                        key={sl.type}
                                        className="portfolio-slice"
                                        cx="100"
                                        cy="100"
                                        r={RADIUS}
                                        stroke={sl.color}
                                        // One slice is the whole ring: no gap.
                                        strokeDasharray={slices.length === 1 ? undefined : `${Math.max(0, sl.length - GAP)} ${CIRCUMFERENCE - sl.length + GAP}`}
                                        strokeDashoffset={-sl.start}
                                        opacity={hovered === null || hovered === i ? 1 : 0.3}
                                        onMouseEnter={() => setHovered(i)}
                                        onMouseLeave={() => setHovered(null)}
                                    />
                                ))}
                            </g>
                        </svg>
                        <div className="portfolio-donut-center" aria-live="polite">
                            <span className="portfolio-donut-label">{active ? active.type : "Total value"}</span>
                            <span className="portfolio-donut-value">{formatUSD(active ? active.worth : s.worth)}</span>
                            {active && <span className="portfolio-donut-share">{active.percent}% of portfolio</span>}
                        </div>
                    </div>

                    <ul className="portfolio-legend">
                        {slices.map((sl, i) => (
                            <li
                                key={sl.type}
                                className={`portfolio-legend-row ${hovered === i ? "is-active" : ""}`}
                                onMouseEnter={() => setHovered(i)}
                                onMouseLeave={() => setHovered(null)}
                                title={plural(sl.count, "property", "properties")}
                            >
                                <span className="portfolio-legend-swatch" style={{ background: sl.color }} aria-hidden="true" />
                                <span className="portfolio-legend-label">{sl.type}</span>
                                <span className="portfolio-legend-share">{sl.percent}%</span>
                                <span className="portfolio-legend-amount">{formatUSD(sl.worth)}</span>
                            </li>
                        ))}
                    </ul>
                </div>
            )}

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

            <p className="portfolio-footnote">Live from the game.</p>
        </div>
    );
}
