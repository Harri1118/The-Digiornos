import { Heart } from "lucide-react";
import { DONATE_URL } from "@/online/config";

// The homepage's small donation footer. Opens in a new tab; the URL lives in online/config.ts.
export default function DonateLink({ href = DONATE_URL }: { href?: string }) {
    return (
        <footer className="menu-donate">
            <a className="menu-donate-link" href={href} target="_blank" rel="noopener noreferrer">
                <Heart size={14} aria-hidden="true" />
                Help a wiseguy out
            </a>
            <span className="menu-donate-note">Keep the lights on at the Bada Bing</span>
        </footer>
    );
}
