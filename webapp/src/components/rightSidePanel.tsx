import type { SampleAddress } from "@/data/sampleAddresses";
import { ArrowRightLeft, Flame, Gavel, MapPin, ShoppingCart, Tag, TrendingUp } from "lucide-react";
import houseImg from "@/assets/house.svg";
import houseBurntImg from "@/assets/house-burnt.svg";
import type { Property } from "@/entities/property/property";
import type { Player } from "@/entities/player/player";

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

// Static for now; these will come from state later.
const destroyed = false;
const isNearby = true;
const nearbyDiscount = 0.1; // 10% off for nearby properties

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

export default function RightSidePanel({ property, me, players, onAuction, onTransfer }: RightSidePanelProps) {
    const ownerId = property?.owned_by ?? null;
    const owner = ownerId === null ? "Unowned" : ownerId === me.id ? "You" : players.find((p) => p.id === ownerId)?.name ?? "Unknown player";
    const propertyValue = property?.worth ?? 0;
    return (
        <div className="panel">
            <h2 className="panel-title">Selected property</h2>
            {property ? (
                <div className="panel-selected">
                    <div className="property-card">
                        <div className="property-card-header">
                            <MapPin size={18} className="property-card-icon" aria-hidden="true" />
                            <p className="property-card-address">{property.address}</p>
                        </div>
                        <img
                            className="property-card-image"
                            src={destroyed ? houseBurntImg : houseImg}
                            alt={destroyed ? "Pixel art of the house, burnt down" : "Pixel art of the house, intact"}
                        />
                    </div>
                    {isNearby && (
                        <div className="panel-nearby">
                            <span>This property is close by</span>
                            <span className="panel-nearby-discount">
                                −{Math.round(nearbyDiscount * 100)}% · {formatUSD(propertyValue * (1 - nearbyDiscount))}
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
                    

            <h3 className="panel-section-label">Actions</h3>
            <div className="panel-actions">
            <div className="panel-trade">
                        <button type="button" className="panel-btn panel-btn-buy">
                            <ShoppingCart size={16} aria-hidden="true" /> Buy
                        </button>
                        <button type="button" className="panel-btn panel-btn-auction" onClick={() => onAuction(property)}>
                            <Gavel size={16} aria-hidden="true" /> Auction
                        </button>
                    </div>
                <button type="button" className="panel-btn panel-btn-invest">
                    <TrendingUp size={16} aria-hidden="true" /> Invest
                </button>
                <button type="button" className="panel-btn panel-btn-sell panel-btn-priced">
                    <span className="panel-btn-label"><Tag size={16} aria-hidden="true" /> Sell</span>
                    <span className="panel-btn-price">+$1,200</span>
                </button>
                <button type="button" className="panel-btn panel-btn-burn panel-btn-priced">
                    <span className="panel-btn-label"><Flame size={16} aria-hidden="true" /> Burn (Collect Insurance)</span>
                    <span className="panel-btn-price">+$1,850</span>
                </button>
                <button type="button" className="panel-btn panel-btn-transfer" onClick={() => onTransfer(property)}>
                    <ArrowRightLeft size={16} aria-hidden="true" /> Transfer Ownership
                </button>
            </div>
                </div>
            ) : (
                <p className="panel-empty">None selected.</p>
            )
            }
        </div>
    )
}
