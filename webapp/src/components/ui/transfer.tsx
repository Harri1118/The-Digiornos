import { useState } from "react";
import { Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import type { Player } from "@/entities/player/player";
import type { Property } from "@/entities/property/property";
import { useGame } from "@/context/gameContext";
import { byName } from "@/lib/names";

type TransferProps = {
    property: Property;
    players: Player[];
    onClose: () => void;
};

// Pick one player and press Transfer: gives them the property (game/rules.ts transfer) and closes.
// A floating, draggable window like the sitdown invite, and it reuses that window's styles.
export default function Transfer({ property, players, onClose }: TransferProps) {
    const [recipient, setRecipient] = useState<string | null>(null); // player id
    const [error, setError] = useState<string | null>(null);
    const [minimized, setMinimized] = useState(false);
    const drag = useDraggable<HTMLDivElement>();
    const { propertiesOf, actions } = useGame();

    return (
        <div className="invite" ref={drag.ref} style={drag.style} role="dialog" aria-label="Transfer ownership">
            {/* The header is the drag handle (its buttons still click normally). */}
            <div className="invite-header" onPointerDown={drag.onPointerDown}>
                <h2 className="invite-title">Transfer ownership</h2>
                <span className="window-controls">
                    <button
                        type="button"
                        className="icon-btn"
                        onClick={() => setMinimized((m) => !m)}
                        aria-label={minimized ? "Restore transfer ownership" : "Minimize transfer ownership"}
                        title={minimized ? "Restore" : "Minimize"}
                    >
                        {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
                    </button>
                    <button type="button" className="icon-btn" onClick={onClose} aria-label="Close transfer ownership" title="Close">
                        <X size={16} aria-hidden="true" />
                    </button>
                </span>
            </div>

            {!minimized && (
                <div className="invite-body">
                    <p className="invite-subtitle">
                        Give <span className="transfer-address">{property.address}</span> to:
                    </p>

                    <ul className="invite-list" role="radiogroup" aria-label="New owner">
                        {byName(players).map((p) => (
                            <li key={p.id}>
                                <label className="invite-row">
                                    <input
                                        type="radio"
                                        name={`transfer-${property.id}`}
                                        className="invite-checkbox"
                                        checked={recipient === p.id}
                                        onChange={() => setRecipient(p.id)}
                                    />
                                    <span className="invite-name">{p.name}</span>
                                    <span className="invite-meta">
                                        {propertiesOf(p.id).length} {propertiesOf(p.id).length === 1 ? "property" : "properties"}
                                    </span>
                                </label>
                            </li>
                        ))}
                    </ul>

                    {error && <p className="invite-hint is-warning" role="status">{error}</p>}

                    <div className="invite-actions">
                        <button type="button" className="invite-btn" onClick={onClose}>
                            Cancel
                        </button>
                        <button
                            type="button"
                            className="invite-btn invite-btn-primary"
                            disabled={!recipient}
                            onClick={async () => {
                                const result = await actions.transfer(property.id, recipient!);
                                if (result.ok) onClose();
                                else setError(result.error);
                            }}
                        >
                            Transfer
                        </button>
                    </div>
                </div>
            )}
        </div>
    );
}
