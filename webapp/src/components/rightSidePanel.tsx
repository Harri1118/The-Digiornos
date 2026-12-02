import { ArrowRightLeft, Flame, Gavel, MapPin, ShoppingCart, Tag, TrendingUp } from "lucide-react";
import CollapsibleSection from "./collapsibleSection";
import WishlistStar from "./wishlistStar";
import InfoTip from "./infoTip";
import { burnTip, investTip, sellTip, tradeCooldownTip } from "@/game/guide";
import { useEffect, useState } from "react";
import { HEALTH, type Property } from "@/entities/property/property";
import { propertyPicture } from "@/data/propertyArt";
import type { Player } from "@/entities/player/player";
import { useGame, type ActionResult } from "@/context/gameContext";
import { buyPrice, burnPayout, burnWaitError, foreclosureChance, GAME_OVER_MESSAGE, incomePerTick, INCOME_INTERVAL_SECONDS, INCOME_RATE, INVEST_STEP, insuranceClaimedError, isJailed, JAIL_MESSAGE, NEARBY_DISCOUNT, sellPrice } from "@/game/rules";

type RightSidePanelProps = {
    property: Property | null;
    // The current player, so their own properties read "You".
    me: Player;
    // Every player in the game, to name a property's owner.
    players: Player[];
    // Opens the floating auction window for the selected property.
    onAuction: (property: Property) => void;
    // Opens the floating transfer-ownership window for the selected property.
    onTransfer: (property: Property) => void;
};

// Once the game is over, every action button is disabled with this reason.
const allOver = { buy: GAME_OVER_MESSAGE, auction: GAME_OVER_MESSAGE, invest: GAME_OVER_MESSAGE, sell: GAME_OVER_MESSAGE, burn: GAME_OVER_MESSAGE, transfer: GAME_OVER_MESSAGE };

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

const BOROUGHS: Record<string, string> = { MN: "Manhattan", BX: "Bronx", BK: "Brooklyn", QN: "Queens", SI: "Staten Island" };
// Missing values show as a dash rather than a blank row.
const orDash = <T,>(value: T | null, format: (v: T) => string) => (value === null ? "—" : format(value));

export default function RightSidePanel({ property, me, players, onAuction, onTransfer }: RightSidePanelProps) {
    const { actions, isNearby, over, mode } = useGame();
    const ownerId = property?.owned_by ?? null;
    const owner = property?.foreclosed
        ? "Bank (foreclosed)"
        : ownerId === null ? "Unowned" : ownerId === me.id ? "You" : players.find((p) => p.id === ownerId)?.name ?? "Unknown player";
    const propertyValue = property?.worth ?? 0;
    // Clicks per button. Each click remounts that button's burst <span>, replaying its pulse animation.
    const [buyPresses, setBuyPresses] = useState(0);
    const [investPresses, setInvestPresses] = useState(0);
    // The last action's result, shown under the buttons (only for the property it was about).
    const [feedback, setFeedback] = useState<{ propertyId: number; result: ActionResult } | null>(null);
    // Ticks every second while the shown property's insurance waiting period runs (the Burn countdown).
    const [now, setNow] = useState(Date.now);
    const burnableAt = property?.burnable_at ? Date.parse(property.burnable_at) : 0;
    useEffect(() => {
        setNow(Date.now());
        if (burnableAt <= Date.now()) return;
        const id = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(id);
    }, [burnableAt]);

    if (!property) {
        return (
            <div className="panel">
                <h2 className="panel-title">Selected property</h2>
                <p className="panel-empty">None selected.</p>
            </div>
        );
    }

    // Why each button is disabled (null = enabled); shown as its tooltip.
    const mine = property.owned_by === me.id && !property.foreclosed;
    const onMarket = property.owned_by === null && !property.foreclosed;
    const nearby = isNearby(property.id);
    const jailed = isJailed(me);
    const notMine = property.foreclosed ? "Foreclosed: off the market for good" : "You don't own this property";
    const auctioned = property.on_auction ? "Up for auction until it closes" : null;
    const viewAuction = mode === "online" && property.on_auction;
    const price = buyPrice(property, nearby);
    const burnt = property.status_health === HEALTH.DISREPAIR;
    const picture = propertyPicture(property);
    const risk = foreclosureChance(property);
    const reasons = over ? allOver : {
        buy: property.foreclosed ? "Foreclosed: off the market for good" : mine ? "You already own it" : !onMarket ? "Not on the market" : me.balance < price ? `Not enough money (${formatUSD(price)})` : null,
        // Online games have no auctions yet.
        // Online, a property up for auction opens its live auction for anyone (to watch or bid).
        auction: viewAuction ? null : !mine ? notMine : jailed ? JAIL_MESSAGE : auctioned,
        invest: !mine ? notMine : auctioned ?? (me.balance < INVEST_STEP ? `Not enough money (${formatUSD(INVEST_STEP)})` : null),
        sell: !mine ? notMine : auctioned,
        burn: !mine ? notMine : jailed ? JAIL_MESSAGE : auctioned ?? (property.insurance_claimed ? insuranceClaimedError(property) : burnt ? "Already burnt: invest to repair it first" : burnWaitError(property, now)),
        transfer: !mine ? notMine : jailed ? JAIL_MESSAGE : auctioned,
    };
    // Async: online, the action is a server call. The result is shown for the property it was about.
    const run = async (action: (id: number) => Promise<ActionResult>) => {
        const id = property.id;
        setFeedback({ propertyId: id, result: await action(id) });
    };
    const shown = feedback?.propertyId === property.id ? feedback.result : null;
    return (
        <div className="panel">
            <h2 className="panel-title">Selected property</h2>
                <div className="panel-selected">
                    <div className="property-card">
                        <div className="property-card-header">
                            <MapPin size={18} className="property-card-icon" aria-hidden="true" />
                            <p className="property-card-address">{property.address}</p>
                            {onMarket && <WishlistStar property={property} />}
                        </div>
                        <img
                            className="property-card-image"
                            src={picture.src}
                            alt={picture.alt}
                        />
                    </div>
                    {nearby && onMarket && (
                        <div className="panel-nearby">
                            <span>This property is close by</span>
                            <span className="panel-nearby-discount">
                                −{Math.round(NEARBY_DISCOUNT * 100)}% · {formatUSD(price)}
                            </span>
                        </div>
                    )}

                    <dl className="panel-details">
                        <div className="panel-detail-row">
                            <dt>Owned by</dt>
                            <dd>{owner}</dd>
                        </div>
                        <div className="panel-detail-row">
                            <dt>Property value</dt>
                            <dd className="panel-detail-value">{formatUSD(propertyValue)}</dd>
                        </div>
                    </dl>
                    {/* A listing someone invested in and sold: why it's priced above the usual market. */}
                    {onMarket && property.vested > 0 && (
                        <p className="panel-note">Previous owners invested {formatUSD(property.vested)} in it: worth includes that.</p>
                    )}

                    <CollapsibleSection title="Property details">
                        <dl className="panel-details">
                            <div className="panel-detail-row">
                                <dt>Vested</dt>
                                <dd className="panel-detail-value">{formatUSD(property.vested)}</dd>
                            </div>
                            {mode === "online" ? (
                                // The server's income: INCOME_RATE of its worth every 30 s to its owner.
                                <div className="panel-detail-row">
                                    <dt>Income</dt>
                                    <dd className={`panel-detail-value ${incomePerTick(property) ? "panel-detail-yield" : ""}`}>
                                        {incomePerTick(property)
                                            ? `+${formatUSD(incomePerTick(property))} / ${INCOME_INTERVAL_SECONDS} s (${INCOME_RATE * 100}%)`
                                            : property.status_health === HEALTH.DISREPAIR ? "None while burnt" : "—"}
                                    </dd>
                                </div>
                            ) : (
                                <div className="panel-detail-row">
                                    <dt>Yield (APY)</dt>
                                    <dd className={`panel-detail-value ${property.vested ? "panel-detail-yield" : ""}`}>
                                        {property.vested
                                            ? `+${(property.apy * 100).toFixed(1)}% · ${formatUSD(property.vested * property.apy)}/yr`
                                            : "—"}
                                    </dd>
                                </div>
                            )}
                            <div className="panel-detail-row">
                                <dt>Times burnt</dt>
                                <dd className="panel-detail-value">{property.burns}{risk > 0 && !property.foreclosed ? ` · ${Math.round(risk * 100)}% foreclosure risk` : ""}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>Property type</dt>
                                <dd>{orDash(property.details?.PropertyType ?? null, String)}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>Borough</dt>
                                <dd>{orDash((property.details?.Borough ?? null), (b) => BOROUGHS[b] ?? b)}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>ZIP code</dt>
                                <dd>{orDash((property.details?.ZipCode ?? null), (z) => String(z).padStart(5, "0"))}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>Tax class</dt>
                                <dd>{orDash((property.details?.curtaxclass ?? null), String)}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>Assessed value</dt>
                                <dd className="panel-detail-value">{orDash((property.details?.AssessTot ?? null), formatUSD)}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>Assessed land</dt>
                                <dd className="panel-detail-value">{orDash((property.details?.AssessLand ?? null), formatUSD)}</dd>
                            </div>
                            <div className="panel-detail-row">
                                <dt>Lot size</dt>
                                <dd className="panel-detail-value">{orDash((property.details?.Shape_Area ?? null), (a) => `${Math.round(a).toLocaleString("en-US")} sq ft`)}</dd>
                            </div>
                        </dl>
                    </CollapsibleSection>

            <h3 className="panel-section-label panel-section-label-tip">Actions <InfoTip tip={tradeCooldownTip(mode === "online")} /></h3>
            <div className="panel-actions">
            <div className="panel-trade">
                        <button
                            type="button"
                            className="panel-btn panel-btn-buy"
                            disabled={!!reasons.buy}
                            title={reasons.buy ?? `Buy for ${formatUSD(price)}`}
                            onClick={() => { setBuyPresses((n) => n + 1); run(actions.buy); }}
                        >
                            <ShoppingCart size={16} aria-hidden="true" /> Buy
                            {buyPresses > 0 && <span key={buyPresses} className="panel-btn-burst" aria-hidden="true" />}
                        </button>
                        <button type="button" className="panel-btn panel-btn-auction" disabled={!!reasons.auction} title={reasons.auction ?? (viewAuction ? "Watch or bid on its live auction" : "Put it up for auction")} onClick={() => onAuction(property)}>
                            <Gavel size={16} aria-hidden="true" /> {viewAuction ? "View auction" : "Auction"}
                        </button>
                    </div>
                <div className="panel-action-row">
                <button
                    type="button"
                    className="panel-btn panel-btn-invest"
                    disabled={!!reasons.invest}
                    title={reasons.invest ?? `Spend ${formatUSD(INVEST_STEP)} renovating: repairs it and raises its worth`}
                    onClick={() => { setInvestPresses((n) => n + 1); run(actions.invest); }}
                >
                    <TrendingUp size={16} aria-hidden="true" /> Invest {formatUSD(INVEST_STEP)}
                    {investPresses > 0 && <span key={investPresses} className="panel-btn-burst" aria-hidden="true" />}
                </button>
                <InfoTip tip={investTip()} />
                </div>
                <div className="panel-action-row">
                <button type="button" className="panel-btn panel-btn-sell panel-btn-priced" disabled={!!reasons.sell} title={reasons.sell ?? (property.uninsured > 0 ? "Sell at 30% over its worth (investments since the last burn aren't marked up)" : "Sell at 30% over its worth")} onClick={() => run(actions.sell)}>
                    <span className="panel-btn-label"><Tag size={16} aria-hidden="true" /> Sell</span>
                    <span className="panel-btn-price">+{formatUSD(sellPrice(property))}</span>
                </button>
                <InfoTip tip={sellTip(mode === "online")} />
                </div>
                <div className="panel-action-row">
                <button
                    type="button"
                    className="panel-btn panel-btn-burn panel-btn-priced"
                    disabled={!!reasons.burn}
                    title={reasons.burn ?? (risk > 0 ? `${Math.round(risk * 100)}% chance the bank forecloses instead (no payout)` : (property.uninsured > 0 ? "Collect 20% over its insured worth (investments since the last burn aren't insured); once while you own it" : "Collect 20% over its worth in insurance; once while you own it"))}
                    onClick={() => run(actions.burn)}
                >
                    <span className="panel-btn-label"><Flame size={16} aria-hidden="true" /> Burn (Collect Insurance)</span>
                    <span className="panel-btn-price">+{formatUSD(burnPayout(property))}</span>
                </button>
                <InfoTip tip={burnTip(mode === "online")} />
                </div>
                <button type="button" className="panel-btn panel-btn-transfer" disabled={!!reasons.transfer} title={reasons.transfer ?? "Give it to another player"} onClick={() => onTransfer(property)}>
                    <ArrowRightLeft size={16} aria-hidden="true" /> Transfer Ownership
                </button>
            </div>
            {shown && (
                <p className={`panel-feedback ${shown.ok ? "is-ok" : "is-error"}`} role="status">
                    {shown.ok ? shown.message : shown.error}
                </p>
            )}
                </div>
        </div>
    )
}
