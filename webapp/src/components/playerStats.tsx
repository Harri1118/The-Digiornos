import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useGame } from "@/context/gameContext";
import type { Player } from "@/entities/player/player";
import { AvatarContent, usePlayerPicture } from "./playerAvatar";
import BotBadge from "./botBadge";
import { HEALTH } from "@/entities/property/property";
import { isJailed } from "@/game/rules";

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

const RADIUS = 70;
const CIRCUMFERENCE = 2 * Math.PI * RADIUS;
const GAP = 2; // surface gap between slices

const HEALTH_LABEL: Record<HEALTH, string> = {
    [HEALTH.INTACT]: "Intact",
    [HEALTH.ENHANCED]: "Renovated",
    [HEALTH.DISREPAIR]: "Burnt",
};

// Modal body: one player's profile, money, and what their net worth is made of (cash, properties,
// renovation money), plus every property they own. Reads the live game, so it updates while open.
// Opened with useUiActions().openPlayerStats(id) (App holds the one modal).
export default function PlayerStats({ playerId }: { playerId: string }) {
    const { me, getPlayer, propertiesOf, crewOf } = useGame();
    const [hovered, setHovered] = useState<number | null>(null);
    const player = getPlayer(playerId);
    if (!player) return null;
    const myCrew = crewOf(me.id);
    const relation = player.id === me.id ? "You" : myCrew && myCrew === crewOf(player.id) ? "Crew" : "Opponent";

    const owned = propertiesOf(player.id);
    const propertyWorth = owned.reduce((sum, p) => sum + p.worth, 0);
    // Renovation money is part of a property's worth; it can't count for more than the worth (e.g. after a burn).
    const renovations = owned.reduce((sum, p) => sum + Math.min(p.vested, p.worth), 0);
    const netWorth = player.balance + propertyWorth;

    // Fixed colour order (validated against the modal surface): cash, properties, renovations.
    const parts = [
        { label: "Cash", value: player.balance, color: "var(--series-1)" },
        { label: "Properties", value: propertyWorth - renovations, color: "var(--series-2)" },
        { label: "Renovations", value: renovations, color: "var(--series-3)" },
    ];
    let start = 0;
    const slices = parts.map((part) => {
        const length = netWorth > 0 ? (part.value / netWorth) * CIRCUMFERENCE : 0;
        const slice = { ...part, share: netWorth > 0 ? part.value / netWorth : 0, length, start };
        start += length;
        return slice;
    });
    // Whole percentages that add up to 100 (largest remainder), so the legend never reads 99% or 101%.
    const exact = slices.map((sl) => sl.share * 100);
    const shown = exact.map(Math.floor);
    const byRemainder = exact.map((v, i) => [v - Math.floor(v), i] as const).sort((a, b) => b[0] - a[0]);
    for (let k = 0; netWorth > 0 && k < 100 - shown.reduce((a, b) => a + b, 0); k++) shown[byRemainder[k]![1]]! += 1;
    const active = hovered === null ? null : slices[hovered];

    return (
        <div className="portfolio stats-modal">
            <header className="stats-modal-header">
                <StatsAvatar player={player} variant={relation === "Opponent" ? "opponent" : "friend"} />
                <div>
                    <h2 className="portfolio-title">
                        {player.name}
                        {player.isBot && <BotBadge />}
                    </h2>
                    <p className="portfolio-subtitle">
                        {player.role} · {relation} ·{" "}
                        <span className={`player-status player-status-${player.status.toLowerCase()}`}>{player.status}</span>
                    </p>
                </div>
            </header>

            <dl className="stats-modal-tiles">
                <div className="portfolio-kpi">
                    <dt>Cash</dt>
                    <dd className="portfolio-kpi-value">{formatUSD(player.balance)}</dd>
                </div>
                <div className="portfolio-kpi">
                    <dt>Property value</dt>
                    <dd className="portfolio-kpi-value">{formatUSD(propertyWorth)}</dd>
                    <dd className="portfolio-kpi-hint">{owned.length} {owned.length === 1 ? "property" : "properties"}</dd>
                </div>
                <div className="portfolio-kpi">
                    <dt>Net worth</dt>
                    <dd className="portfolio-kpi-value">{formatUSD(netWorth)}</dd>
                    <dd className="portfolio-kpi-hint">Cash + property value</dd>
                </div>
                <div className="portfolio-kpi">
                    <dt>Foreclosures</dt>
                    <dd className={`portfolio-kpi-value ${isJailed(player) ? "stats-modal-alert" : ""}`}>{player.foreclosures}</dd>
                    <dd className="portfolio-kpi-hint">{isJailed(player) ? "In jail" : "Jail risk from 5"}</dd>
                </div>
            </dl>

            <h3 className="panel-section-label">Assets & investments</h3>
            <div className="portfolio-allocation">
                <div className="portfolio-donut">
                    <svg viewBox="0 0 200 200" role="img" aria-label={`${player.name}'s net worth: ${slices.map((s) => `${s.label} ${formatUSD(s.value)}`).join(", ")}`}>
                        <g transform="rotate(-90 100 100)">
                            {slices.map((s, i) =>
                                s.length > GAP ? (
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
                                ) : null,
                            )}
                        </g>
                    </svg>
                    <div className="portfolio-donut-center" aria-live="polite">
                        <span className="portfolio-donut-label">{active ? active.label : "Net worth"}</span>
                        <span className="portfolio-donut-value">{formatUSD(active ? active.value : netWorth)}</span>
                        {active && <span className="portfolio-donut-share">{shown[hovered!]}% of net worth</span>}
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
                            <span className="portfolio-legend-share">{shown[i]}%</span>
                            <span className="portfolio-legend-amount">{formatUSD(s.value)}</span>
                        </li>
                    ))}
                </ul>
            </div>

            <h3 className="panel-section-label">Properties</h3>
            {owned.length === 0 ? (
                <p className="panel-empty">No properties owned.</p>
            ) : (
                <div className="scoreboard-scroll">
                    <table className="scoreboard-table stats-modal-table">
                        <thead>
                            <tr>
                                <th scope="col">Address</th>
                                <th scope="col" className="num">Worth</th>
                                <th scope="col" className="num">Renovations</th>
                                <th scope="col">Health</th>
                            </tr>
                        </thead>
                        <tbody>
                            {owned.map((p) => (
                                <tr key={p.id}>
                                    <th scope="row" className="stats-modal-address">{p.address}</th>
                                    <td className="num">{formatUSD(p.worth)}</td>
                                    <td className="num">{p.vested ? formatUSD(p.vested) : "—"}</td>
                                    <td>{HEALTH_LABEL[p.status_health]}{p.on_auction ? " · At auction" : ""}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </div>
    );
}

// The pane's avatar. With a picture (a character's, bundled or uploaded) it's a button that shows the
// picture large; a profile icon or initials isn't clickable (there's nothing more to see).
function StatsAvatar({ player, variant }: { player: Player; variant: "friend" | "opponent" }) {
    const picture = usePlayerPicture(player);
    const [expanded, setExpanded] = useState(false);
    const buttonRef = useRef<HTMLButtonElement>(null);
    const className = `stats-modal-avatar other-player-avatar other-player-avatar-${variant}`;
    if (!picture) {
        return (
            <span className={className} aria-hidden="true">
                <AvatarContent player={player} />
            </span>
        );
    }
    return (
        <>
            <button
                ref={buttonRef}
                type="button"
                className={`${className} avatar-btn`}
                aria-label={`View ${player.name}'s picture`}
                aria-haspopup="dialog"
                title="View picture"
                onClick={() => setExpanded(true)}
            >
                <AvatarContent player={player} />
            </button>
            {expanded && (
                <PictureLightbox
                    src={picture}
                    name={player.name}
                    onClose={() => {
                        setExpanded(false);
                        buttonRef.current?.focus();
                    }}
                />
            )}
        </>
    );
}

// The picture, large, over the stats modal. Closes on any click, Esc or ×. Its Esc is caught first
// (capture) and stopped, so it closes only the picture, not the stats modal under it.
function PictureLightbox({ src, name, onClose }: { src: string; name: string; onClose: () => void }) {
    const closeRef = useRef<HTMLButtonElement>(null);
    const onCloseRef = useRef(onClose);
    onCloseRef.current = onClose;
    useEffect(() => {
        closeRef.current?.focus();
        const onKey = (e: KeyboardEvent) => {
            if (e.key !== "Escape") return;
            e.stopPropagation();
            onCloseRef.current();
        };
        window.addEventListener("keydown", onKey, true);
        return () => window.removeEventListener("keydown", onKey, true);
    }, []);
    // Portalled to <body>; React events still bubble to the modal, whose content stops them there.
    return createPortal(
        <div className="lightbox" role="dialog" aria-modal="true" aria-label={`${name}'s picture`} onClick={onClose}>
            <button ref={closeRef} type="button" className="modal-close-btn lightbox-close" aria-label="Close picture">
                &times;
            </button>
            <figure className="lightbox-figure">
                <img className="lightbox-img" src={src} alt={name} />
                <figcaption className="lightbox-caption">{name}</figcaption>
            </figure>
        </div>,
        document.body,
    );
}
