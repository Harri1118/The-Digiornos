import { Star } from "lucide-react";
import type { Property } from "@/entities/property/property";
import { useWishlist } from "@/context/wishlist";

// Stars / unstars a market listing (filled = on the wishlist). Only shown for listings on the market.
export default function WishlistStar({ property }: { property: Property }) {
    const { has, toggle } = useWishlist();
    const on = has(property.id);
    const label = on ? `Remove ${property.address} from wishlist` : `Add ${property.address} to wishlist`;
    return (
        <button
            type="button"
            className={`wishlist-star ${on ? "is-on" : ""}`}
            aria-pressed={on}
            aria-label={label}
            title={on ? "Remove from wishlist" : "Add to wishlist"}
            onClick={() => toggle(property)}
        >
            <Star size={16} fill={on ? "currentColor" : "none"} aria-hidden="true" />
        </button>
    );
}
