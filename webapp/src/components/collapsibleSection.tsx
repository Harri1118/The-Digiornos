import type { ReactNode } from "react";
import { ChevronRight } from "lucide-react";

// A section whose heading toggles it open and closed (styled by .panel-collapsible in index.css).
export default function CollapsibleSection({ title, defaultOpen = false, children }: { title: string; defaultOpen?: boolean; children: ReactNode }) {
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
