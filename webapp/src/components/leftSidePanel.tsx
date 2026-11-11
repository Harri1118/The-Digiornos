import { loadOtherPlayers, type Player } from "@/entities/player/player";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Building2, CalendarPlus, ChevronRight, MapPin, MessageCircle, MoreHorizontal, UserPlus, Users, UserX, Wallet } from "lucide-react";
import { HEALTH, type Property } from "@/entities/property/property";
import Modal from "./ui/modal";
import PortfolioOverview from "./portfolioOverview";
import NewsFeed, { NewsLog } from "./newsFeed";
import { SAMPLE_NEWS } from "@/data/sampleNews";
import type { SitdownRequest } from "./ui/invite";
import { useProperties } from "@/context/propertiesContext";

type LeftSidePanelProps = {
    player: Player;
    onOpenChat: (playerName: string) => void;
    onCallSitdown: (sitdown: SitdownRequest) => void;
    // News events with id <= this were cleared from the feed (still in the full log).
    newsClearedThrough: number;
    onClearNews: (throughId: number) => void;
};

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// Tony's crew are friends; everyone else is an opponent.
const FRIEND_NAMES = new Set(["Tony Soprano", "Christopher Moltisanti", "Paulie Walnuts", "Silvio Dante", "Bobby Baccalieri"]);
const otherPlayers = loadOtherPlayers();
const friends = otherPlayers.filter((p) => FRIEND_NAMES.has(p.name));
const opponents = otherPlayers.filter((p) => !FRIEND_NAMES.has(p.name));

const initialsOf = (name: string) => name.split(" ").map((w) => w[0]).join("").slice(0, 2);

export default function LeftSidePanel({ player, onOpenChat, onCallSitdown, newsClearedThrough, onClearNews }: LeftSidePanelProps){
    //const [myLocations, setLocations] = useState(0);

    const { properties, propertiesOf } = useProperties();
    const myProperties = propertiesOf(player.id);
    // Placeholder until real location: the first ten properties on the map.
    const nearbyProperties = useMemo(() => properties.filter((p) => p.rawObj.location != null).slice(0, 10), [properties]);

    const initials = initialsOf(player.name);
    const portfolioWorth = myProperties.reduce((sum, p) => sum + p.worth, 0);

    const [isModalOpen, setIsModalOpen] = useState<boolean>(false);
    const [newsLogOpen, setNewsLogOpen] = useState(false);

    return (
        <div className="panel">
            <div className="player-header">
                <div className="player-avatar" aria-hidden="true">{initials}</div>
                <div className="player-identity">
                    <h2 className="player-name">{player.name}</h2>
                    <span className={`player-status player-status-${player.status.toLowerCase()}`}>
                        {player.status}
                    </span>
                </div>
            </div>

            <div className="player-balance">
                <span className="player-balance-label">
                    <Wallet size={14} aria-hidden="true" /> Balance
                </span>
                <span className="player-balance-value">{formatUSD(player.balance)}</span>
            </div>

            <div className="player-stats">
                <div className="player-stat">
                    <span className="player-stat-label">Properties</span>
                    <span className="player-stat-value">{myProperties.length}</span>
                </div>
                <button
                    type="button"
                    className="player-stat player-stat-button"
                    onClick={() => setIsModalOpen(true)}
                    aria-haspopup="dialog"
                    title="View my portfolio"
                >
                    <span className="player-stat-label">
                        Portfolio <ChevronRight size={12} aria-hidden="true" />
                    </span>
                    <span className="player-stat-value">{formatUSD(portfolioWorth)}</span>
                </button>
            </div>
            <Modal isOpen={isModalOpen} onClose={() => setIsModalOpen(false)}>
                <PortfolioOverview player={player} />
            </Modal>
            <CollapsibleSection title="My properties" defaultOpen>
                <PropertyList properties={myProperties} emptyText="No properties owned." />
            </CollapsibleSection>

            <CollapsibleSection title="Close by properties">
                <PropertyList properties={nearbyProperties} emptyText="No properties close by." />
            </CollapsibleSection>

            <CollapsibleSection title="Crew">
                <OtherPlayerList players={friends} variant="friend" emptyText="No friends yet." onOpenChat={onOpenChat} />
                <button type="button" className="sitdown-btn sitdown-btn-crew" onClick={() => onCallSitdown({ id: "crew", title: "Call a crew sitdown", players: friends })}>
                    <Users size={15} aria-hidden="true" /> Call a crew sitdown
                </button>
            </CollapsibleSection>

            <CollapsibleSection title="Opponents">
                <OtherPlayerList players={opponents} variant="opponent" emptyText="No opponents." onOpenChat={onOpenChat} />
            </CollapsibleSection>

            <CollapsibleSection title="Recent news" defaultOpen>
                <NewsFeed
                    items={SAMPLE_NEWS}
                    clearedThrough={newsClearedThrough}
                    onClear={onClearNews}
                    onViewAll={() => setNewsLogOpen(true)}
                />
            </CollapsibleSection>
            <Modal isOpen={newsLogOpen} onClose={() => setNewsLogOpen(false)} className="modal-content-fullscreen">
                <NewsLog items={SAMPLE_NEWS} />
            </Modal>

            <button type="button" className="sitdown-btn" onClick={() => onCallSitdown({ id: "all", title: "Call a sitdown", players: otherPlayers })}>
                <CalendarPlus size={15} aria-hidden="true" /> Call a sitdown
            </button>
        </div>
    )
}

function CollapsibleSection({ title, defaultOpen = false, children }: { title: string; defaultOpen?: boolean; children: ReactNode }) {
    return (
        <details className="panel-collapsible" open={defaultOpen}>
            <summary className="panel-section-label">
                {title}
                <ChevronRight size={14} className="panel-collapsible-chevron" aria-hidden="true" />
            </summary>
            {children}
        </details>
    );
}

function OtherPlayerList({ players, variant, emptyText, onOpenChat }: { players: Player[]; variant: "friend" | "opponent"; emptyText: string; onOpenChat: (playerName: string) => void }) {
    if (players.length === 0) {
        return <p className="panel-empty">{emptyText}</p>;
    }
    return (
        <ul className="other-players">
            {players.map((p) => (
                <OtherPlayerItem key={p.name} player={p} variant={variant} onOpenChat={onOpenChat} />
            ))}
        </ul>
    );
}

function OtherPlayerItem({ player, variant, onOpenChat }: { player: Player; variant: "friend" | "opponent"; onOpenChat: (playerName: string) => void }) {
    const [expanded, setExpanded] = useState(false);
    const [menuOpen, setMenuOpen] = useState(false);
    const menuRef = useRef<HTMLDivElement>(null);
    const owned = useProperties().propertiesOf(player.id);

    // Close the "..." menu on an outside click or Escape.
    useEffect(() => {
        if (!menuOpen) return;
        const onPointer = (e: MouseEvent) => {
            if (!menuRef.current?.contains(e.target as Node)) setMenuOpen(false);
        };
        const onKey = (e: KeyboardEvent) => e.key === "Escape" && setMenuOpen(false);
        document.addEventListener("mousedown", onPointer);
        document.addEventListener("keydown", onKey);
        return () => {
            document.removeEventListener("mousedown", onPointer);
            document.removeEventListener("keydown", onKey);
        };
    }, [menuOpen]);

    return (
        <li className={`other-player ${expanded ? "is-expanded" : ""}`}>
            <div className="other-player-row">
                <button
                    type="button"
                    className="other-player-toggle"
                    aria-expanded={expanded}
                    onClick={() => setExpanded((o) => !o)}
                >
                    <span className={`other-player-avatar other-player-avatar-${variant}`} aria-hidden="true">
                        {initialsOf(player.name)}
                    </span>
                    <span className="other-player-info">
                        <span className="other-player-name">{player.name}</span>
                        <span className="other-player-meta">
                            {owned.length} {owned.length === 1 ? "property" : "properties"}
                        </span>
                    </span>
                </button>

                <button type="button" className="icon-btn" aria-label={`Chat with ${player.name}`} title="Chat" onClick={() => onOpenChat(player.name)}>
                    <MessageCircle size={16} aria-hidden="true" />
                </button>

                <div className="other-player-menu-wrap" ref={menuRef}>
                    <button
                        type="button"
                        className={`icon-btn ${menuOpen ? "is-active" : ""}`}
                        aria-label={`More options for ${player.name}`}
                        aria-haspopup="menu"
                        aria-expanded={menuOpen}
                        onClick={() => setMenuOpen((o) => !o)}
                    >
                        <MoreHorizontal size={16} aria-hidden="true" />
                    </button>
                    {menuOpen && (
                        <div className="other-player-menu" role="menu">
                            {/* Friends are already in the Social Club, so they can be kicked; opponents can be invited. */}
                            {variant === "friend" ? (
                                <button
                                    type="button"
                                    role="menuitem"
                                    className="other-player-menu-item other-player-menu-item-danger"
                                    onClick={() => setMenuOpen(false)}
                                >
                                    <UserX size={15} aria-hidden="true" /> Kick from Social Club
                                </button>
                            ) : (
                                <button
                                    type="button"
                                    role="menuitem"
                                    className="other-player-menu-item"
                                    onClick={() => setMenuOpen(false)}
                                >
                                    <UserPlus size={15} aria-hidden="true" /> Invite to Social Club
                                </button>
                            )}
                        </div>
                    )}
                </div>

                {/* Decorative: clicks here land on the toggle's row-wide hit area (see .other-player-toggle::after). */}
                <ChevronRight size={14} className="other-player-chevron" aria-hidden="true" />
            </div>

            {expanded && (
                <div className="other-player-body">
                    <PropertyList properties={owned} emptyText="No properties owned." />
                </div>
            )}
        </li>
    );
}

// Outline colour + label per property health. Mapped from the enum (not built from its string
// value) so the misspelt HEALTH.DISREPAIR value "Disrepear" never reaches the UI.
const HEALTH_STYLE: Record<HEALTH, { className: string; label: string }> = {
    [HEALTH.INTACT]: { className: "is-intact", label: "Intact" },
    [HEALTH.ENHANCED]: { className: "is-enhanced", label: "Enhanced" },
    [HEALTH.DISREPAIR]: { className: "is-disrepair", label: "Disrepair" },
};

function PropertyList({ properties, emptyText }: { properties: Property[]; emptyText: string }) {
    if (properties.length === 0) {
        return (
            <p className="panel-empty">
                <Building2 size={16} aria-hidden="true" /> {emptyText}
            </p>
        );
    }
    return (
        <ul className="player-properties">
            {properties.map((item) => {
                const health = HEALTH_STYLE[item.status_health];
                return (
                    <li key={item.id}>
                        <button
                            type="button"
                            className={`player-property ${health.className}`}
                            title={`${item.address} (${health.label})`}
                        >
                            <MapPin size={16} className="player-property-icon" aria-hidden="true" />
                            <span className="player-property-address">{item.address}</span>
                            <span className="player-property-meta">
                                <span className="player-property-worth">{formatUSD(item.worth)}</span>
                                <span className="player-property-health">{health.label}</span>
                            </span>
                            <ChevronRight size={14} className="player-property-chevron" aria-hidden="true" />
                        </button>
                    </li>
                );
            })}
        </ul>
    );
}
