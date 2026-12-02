import type { Player } from "@/entities/player/player";
import { isJailed, JAIL_MESSAGE, MAX_CREW_NAME } from "@/game/rules";
import { useEffect, useMemo, useRef, useState } from "react";
import { Building2, ChartPie, CalendarPlus, ChevronRight, MapPin, MessageCircle, MoreHorizontal, UserPlus, Users, UserX, Wallet } from "lucide-react";
import { HEALTH, type Property } from "@/entities/property/property";
import Modal from "./ui/modal";
import PortfolioOverview from "./portfolioOverview";
import NewsFeed, { NewsLog } from "./newsFeed";
import Requests from "./online/requests";
import PenaltySummary from "./online/penalties";
import InfoTip from "./infoTip";
import { moneyTip } from "@/game/guide";
import OnlineNewsLog from "./online/newsLog";
import { useOnline } from "@/online/onlineContext";
import { byPriceDesc } from "@/lib/propertyOrder";
import { unreadFrom } from "@/online/social";
import type { SitdownRequest } from "./ui/invite";
import { useGame, useProperties, type ActionResult } from "@/context/gameContext";
import { useUiActions } from "@/context/uiActions";
import CollapsibleSection from "./collapsibleSection";
import { AvatarContent } from "./playerAvatar";
import AiBadge from "./aiBadge";
import BotBadge from "./botBadge";
import { byName } from "@/lib/names";
import { useWishlist } from "@/context/wishlist";
import WishlistStar from "./wishlistStar";

type LeftSidePanelProps = {
    player: Player;
    onOpenChat: (playerName: string) => void;
    onCallSitdown: (sitdown: SitdownRequest) => void;
    // Shows a property in the right panel (the rows in the property lists).
    onSelectProperty: (id: number) => void;
};

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

export default function LeftSidePanel({ player, onOpenChat, onCallSitdown, onSelectProperty }: LeftSidePanelProps){
    //const [myLocations, setLocations] = useState(0);

    const { properties, propertiesOf, isNearby, others: otherPlayers, news, crewOf, mode, newsClearedThrough, clearNews } = useGame();
    const debtLimitSeconds = useOnline()?.penalties?.debt_limit_seconds ?? null;
    // Your crew's members; everyone else (including other crews) is an opponent. Everyone starts as an opponent.
    const myCrew = crewOf(player.id);
    const friends = otherPlayers.filter((p) => myCrew?.memberIds.includes(p.id));
    const opponents = otherPlayers.filter((p) => !myCrew?.memberIds.includes(p.id));
    // Jailed players can't call sitdowns.
    const sitdownBlocked = isJailed(player) ? JAIL_MESSAGE : undefined;
    const myProperties = propertiesOf(player.id);
    // Placeholder until real location: dev games, the first ten properties on the map (isNearby); none online.
    const nearbyProperties = useMemo(() => properties.filter((p) => isNearby(p.id)), [properties, isNearby]);
    // What can be bought: nobody owns it and the bank hasn't foreclosed it.
    const marketProperties = useMemo(() => byPriceDesc(properties.filter((p) => p.owned_by === null && !p.foreclosed)), [properties]);
    // Starred market listings (context/wishlist.ts), highest price first.
    const wishlist = useWishlist().properties;

    const portfolioWorth = myProperties.reduce((sum, p) => sum + p.worth, 0);

    const [isModalOpen, setIsModalOpen] = useState<boolean>(false);
    // "Show player stats" from a player's ⋯ menu (App holds the modal).
    const { openPlayerStats } = useUiActions();
    const [newsLogOpen, setNewsLogOpen] = useState(false);

    return (
        <div className="panel">
            {/* Online: what's waiting for my answer (DM requests, sitdown / crew / auction invites) */}
            {mode === "online" && <Requests onOpenChat={onOpenChat} />}
            <div className="player-header">
                <div className="player-avatar" aria-hidden="true"><AvatarContent player={player} /></div>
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
                    <InfoTip tip={moneyTip(mode === "online", debtLimitSeconds)} />
                </span>
                <span className="player-balance-value">{formatUSD(player.balance)}</span>
            </div>
            {mode === "online" && <PenaltySummary balance={player.balance} />}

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
                <PropertyList properties={myProperties} emptyText="No properties owned." onSelect={onSelectProperty} />
            </CollapsibleSection>

            <CollapsibleSection title="Wishlist">
                <PropertyList properties={wishlist} emptyText="Star a property on the market to keep an eye on it." onSelect={onSelectProperty} showInvested withStar />
            </CollapsibleSection>

            <CollapsibleSection title="On the market">
                <PropertyList properties={marketProperties} emptyText="Nothing on the market right now." onSelect={onSelectProperty} showInvested withStar />
            </CollapsibleSection>

            <CollapsibleSection title="Close by properties">
                <PropertyList properties={nearbyProperties} emptyText="No properties close by." onSelect={onSelectProperty} />
            </CollapsibleSection>

            <CollapsibleSection title="Crew">
                {myCrew ? (
                    <>
                        <CrewCard />
                        <OtherPlayerList players={friends} variant="friend" emptyText="No members yet. Invite players from Opponents (⋯ menu)." onOpenChat={onOpenChat} onShowStats={openPlayerStats} />
                        <button type="button" className="sitdown-btn sitdown-btn-crew" disabled={!!sitdownBlocked} title={sitdownBlocked} onClick={() => onCallSitdown({ id: "crew", title: "Call a crew sitdown", players: friends })}>
                            <Users size={15} aria-hidden="true" /> Call a crew sitdown
                        </button>
                    </>
                ) : (
                    <CreateCrewForm />
                )}
            </CollapsibleSection>

            <CollapsibleSection title="Opponents">
                <OtherPlayerList players={opponents} variant="opponent" emptyText="No opponents." onOpenChat={onOpenChat} onShowStats={openPlayerStats} />
            </CollapsibleSection>

            <CollapsibleSection title="Recent news" defaultOpen>
                <NewsFeed
                    items={news}
                    clearedThrough={newsClearedThrough}
                    onClear={(id) => void clearNews(id)}
                    onViewAll={() => setNewsLogOpen(true)}
                />
            </CollapsibleSection>
            <Modal isOpen={newsLogOpen} onClose={() => setNewsLogOpen(false)} className="modal-content-fullscreen">
                {mode === "online" ? <OnlineNewsLog /> : <NewsLog items={news} />}
            </Modal>

            <button type="button" className="sitdown-btn" disabled={!!sitdownBlocked} title={sitdownBlocked} onClick={() => onCallSitdown({ id: "all", title: "Call a sitdown", players: otherPlayers })}>
                <CalendarPlus size={15} aria-hidden="true" /> Call a sitdown
            </button>
        </div>
    )
}

// Not in a crew: name one to found it (you become its Capo).
function CreateCrewForm() {
    const { actions } = useGame();
    const [name, setName] = useState("");
    const [error, setError] = useState<string | null>(null);
    return (
        <form
            className="crew-create"
            onSubmit={async (e) => {
                e.preventDefault();
                const result = await actions.createCrew(name);
                if (result.ok) setName("");
                setError(result.ok ? null : result.error);
            }}
        >
            <p className="crew-create-hint">You're not in a crew. Name one to found it; you'll be its Capo.</p>
            <div className="crew-create-row">
                <input
                    className="crew-create-input"
                    value={name}
                    maxLength={MAX_CREW_NAME}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="Crew name"
                    aria-label="Crew name"
                />
                <button type="submit" className="crew-btn" disabled={!name.trim()}>
                    <Users size={14} aria-hidden="true" /> Create
                </button>
            </div>
            {error && <p className="crew-error" role="status">{error}</p>}
        </form>
    );
}

// Your crew: its name, its capo, and Dissolve (capo) or Leave (member).
function CrewCard() {
    const { me, crewOf, getPlayer, actions } = useGame();
    const [error, setError] = useState<string | null>(null);
    const crew = crewOf(me.id);
    if (!crew) return null;
    const isCapo = crew.capoId === me.id;
    return (
        <div className="crew-card">
            <div className="crew-card-info">
                <span className="crew-card-name">{crew.name}</span>
                <span className="crew-card-meta">
                    Capo: {isCapo ? "You" : getPlayer(crew.capoId)?.name} · {crew.memberIds.length} {crew.memberIds.length === 1 ? "member" : "members"}
                </span>
            </div>
            <button
                type="button"
                className="crew-btn crew-btn-danger"
                onClick={async () => {
                    const r = await actions.leaveCrew();
                    setError(r.ok ? null : r.error);
                }}
                title={isCapo ? "Ends the crew for everyone" : "Leave this crew"}
            >
                {isCapo ? "Dissolve" : "Leave"}
            </button>
            {error && <p className="crew-error" role="status">{error}</p>}
        </div>
    );
}

function OtherPlayerList({ players, variant, emptyText, onOpenChat, onShowStats }: { players: Player[]; variant: "friend" | "opponent"; emptyText: string; onOpenChat: (playerName: string) => void; onShowStats: (playerId: string) => void }) {
    if (players.length === 0) {
        return <p className="panel-empty">{emptyText}</p>;
    }
    return (
        <ul className="other-players">
            {byName(players).map((p) => (
                <OtherPlayerItem key={p.name} player={p} variant={variant} onOpenChat={onOpenChat} onShowStats={onShowStats} />
            ))}
        </ul>
    );
}

function OtherPlayerItem({ player, variant, onOpenChat, onShowStats }: { player: Player; variant: "friend" | "opponent"; onOpenChat: (playerName: string) => void; onShowStats: (playerId: string) => void }) {
    const [expanded, setExpanded] = useState(false);
    const [menuOpen, setMenuOpen] = useState(false);
    const menuRef = useRef<HTMLDivElement>(null);
    const owned = useProperties().propertiesOf(player.id);
    const { me, crewOf, crewInvitePending, actions } = useGame();
    const online = useOnline();
    // Online: unread DMs from them, and a DM request from them waiting for my answer.
    const unread = online ? unreadFrom(online.social, player.id) : 0;
    const asksToTalk = !!online?.invites.dms.some((r) => r.from_player_id === player.id);
    // The last crew action's answer, under the row for a moment (the menu closes on a pick).
    const [feedback, setFeedback] = useState<ActionResult | null>(null);
    useEffect(() => {
        if (!feedback) return;
        const id = setTimeout(() => setFeedback(null), 5000);
        return () => clearTimeout(id);
    }, [feedback]);
    const myCrew = crewOf(me.id);
    const theirCrew = crewOf(player.id);
    const isCapo = myCrew?.capoId === me.id;
    const inMyCrew = !!myCrew && myCrew === theirCrew;
    const pending = crewInvitePending(player.id);
    const inviteBlocked = !myCrew ? "Create a crew first" : !isCapo ? "Only your crew's Capo can invite players" : pending ? "Waiting for their answer" : null;
    const leadsAnotherCrew = !!theirCrew && !inMyCrew && theirCrew.capoId === player.id;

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
                        <AvatarContent player={player} />
                    </span>
                    <span className="other-player-info">
                        {/* The badge sits outside the name's ellipsis, so a long name never hides it */}
                        <span className="other-player-name-row">
                            <span className="other-player-name">{player.name}</span>
                            {player.isAgent && <AiBadge />}
                            {player.isBot && <BotBadge />}
                        </span>
                        <span className="other-player-meta">
                            {owned.length} {owned.length === 1 ? "property" : "properties"}
                            {theirCrew && !inMyCrew && ` · ${theirCrew.capoId === player.id ? "Capo of " : ""}${theirCrew.name}`}
                            {isJailed(player) && <span className="other-player-jailed"> · In jail</span>}
                            {player.out && <span className="other-player-out"> · Out ({player.out === "flipped" ? "flipped" : "debt"})</span>}
                        </span>
                    </span>
                </button>

                <button
                    type="button"
                    className={`icon-btn chat-icon-btn ${unread || asksToTalk ? "has-unread" : ""}`}
                    aria-label={`Chat with ${player.name}${unread ? ` (${unread} unread)` : asksToTalk ? " (wants to talk)" : ""}`}
                    title={asksToTalk ? "Wants to talk: open to answer" : unread ? `${unread} unread` : "Chat"}
                    onClick={() => onOpenChat(player.name)}
                >
                    <MessageCircle size={16} aria-hidden="true" />
                    {(unread > 0 || asksToTalk) && <span className="unread-dot" aria-hidden="true">{unread || "!"}</span>}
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
                            <button
                                type="button"
                                role="menuitem"
                                className="other-player-menu-item"
                                onClick={() => {
                                    setMenuOpen(false);
                                    onShowStats(player.id);
                                }}
                            >
                                <ChartPie size={15} aria-hidden="true" /> Show player stats
                            </button>
                            {/* Crew: your crew's Capo kicks members and invites anyone else (a Capo brings their whole crew). */}
                            {inMyCrew ? (
                                isCapo && (
                                    <button
                                        type="button"
                                        role="menuitem"
                                        className="other-player-menu-item other-player-menu-item-danger"
                                        onClick={async () => {
                                            setMenuOpen(false);
                                            setFeedback(await actions.kickFromCrew(player.id));
                                        }}
                                    >
                                        <UserX size={15} aria-hidden="true" /> Kick from crew
                                    </button>
                                )
                            ) : (
                                <button
                                    type="button"
                                    role="menuitem"
                                    className="other-player-menu-item"
                                    disabled={!!inviteBlocked}
                                    title={inviteBlocked ?? (leadsAnotherCrew ? `Merges ${theirCrew!.name} into ${myCrew!.name}` : undefined)}
                                    onClick={async () => {
                                        setMenuOpen(false);
                                        setFeedback(await actions.inviteToCrew(player.id));
                                    }}
                                >
                                    <UserPlus size={15} aria-hidden="true" /> {pending ? "Invite sent" : leadsAnotherCrew ? "Invite to crew (merge)" : "Invite to crew"}
                                </button>
                            )}
                        </div>
                    )}
                </div>

                {/* Decorative: clicks here land on the toggle's row-wide hit area (see .other-player-toggle::after). */}
                <ChevronRight size={14} className="other-player-chevron" aria-hidden="true" />
            </div>
            {feedback && (
                <p className={`request-feedback ${feedback.ok ? "is-ok" : "is-error"}`} role="status">
                    {feedback.ok ? feedback.message : feedback.error}
                </p>
            )}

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
    [HEALTH.ENHANCED]: { className: "is-enhanced", label: "Renovated" },
    [HEALTH.DISREPAIR]: { className: "is-disrepair", label: "Disrepair" },
};

// `onSelect`: clicking a row shows that property in the right panel.
// `showInvested` (the market): a listing someone invested in shows how much, since its worth (price) includes it.
// `withStar` (market listings only): each row gets its wishlist star, next to the row (not inside its button).
function PropertyList({ properties, emptyText, onSelect, showInvested, withStar }: { properties: Property[]; emptyText: string; onSelect?: (id: number) => void; showInvested?: boolean; withStar?: boolean }) {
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
                    <li key={item.id} className={withStar ? "player-property-item" : undefined}>
                        <button
                            type="button"
                            className={`player-property ${health.className}`}
                            title={`${item.address} (${health.label})`}
                            onClick={onSelect && (() => onSelect(item.id))}
                        >
                            <MapPin size={16} className="player-property-icon" aria-hidden="true" />
                            <span className="player-property-address">{item.address}</span>
                            <span className="player-property-meta">
                                <span className="player-property-worth">{formatUSD(item.worth)}</span>
                                <span className="player-property-health">{health.label}</span>
                                {showInvested && item.vested > 0 && (
                                    <span className="player-property-invested">{formatUSD(item.vested)} invested</span>
                                )}
                            </span>
                            <ChevronRight size={14} className="player-property-chevron" aria-hidden="true" />
                        </button>
                        {withStar && <WishlistStar property={item} />}
                    </li>
                );
            })}
        </ul>
    );
}
