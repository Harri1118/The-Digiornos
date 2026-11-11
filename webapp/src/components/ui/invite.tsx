import type { Player } from "@/entities/player/player";
import { useState } from "react";
import { Maximize2, Minus, X } from "lucide-react";
import { useDraggable } from "@/hooks/useDraggable";
import { useGame, type ActionResult } from "@/context/gameContext";
import { isJailed, MIN_SITDOWN_PLAYERS } from "@/game/rules";
import { byName } from "@/lib/names";

// What the left panel asks App to open: one floating invite window per sitdown type.
export type SitdownRequest = {
    id: "all" | "crew";
    title: string;
    players: Player[];
};

type InvitePanelProps = {
    title: string;
    players: Player[];
    onClose: () => void;
    // Starts the sitdown with the ticked players (refused e.g. in jail).
    onBegin: (members: Player[]) => Promise<ActionResult>;
};

// A floating, draggable window (like ChatBox), not a modal: the rest of the page stays usable.
export default function Invite({ title, players, onClose, onBegin }: InvitePanelProps) {
    const [invited, setInvited] = useState<Set<string>>(new Set());
    const drag = useDraggable<HTMLDivElement>();
    const [minimized, setMinimized] = useState(false);
    const { propertiesOf, getPlayer } = useGame();
    const [error, setError] = useState<string | null>(null);
    // Jailed players can't join a sitdown. `players` was captured when the window opened, so read live status.
    const jailed = (p: Player) => isJailed(getPlayer(p.id) ?? p);
    const invitable = players.filter((p) => !jailed(p));

    const allInvited = invitable.length > 0 && invitable.every((p) => invited.has(p.name));
    // A sitdown needs at least two invited players.
    const enoughInvited = invited.size >= MIN_SITDOWN_PLAYERS;

    const toggle = (name: string) =>
        setInvited((prev) => {
            const next = new Set(prev);
            if (next.has(name)) next.delete(name);
            else next.add(name);
            return next;
        });

    return (
        <div className="invite" ref={drag.ref} style={drag.style} role="dialog" aria-label={title}>
            {/* The header is the drag handle (its buttons still click normally). */}
            <div className="invite-header" onPointerDown={drag.onPointerDown}>
                <h2 className="invite-title">{title}</h2>
                <span className="window-controls">
                    <button
                        type="button"
                        className="icon-btn"
                        onClick={() => setMinimized((m) => !m)}
                        aria-label={minimized ? `Restore ${title}` : `Minimize ${title}`}
                        title={minimized ? "Restore" : "Minimize"}
                    >
                        {minimized ? <Maximize2 size={14} aria-hidden="true" /> : <Minus size={16} aria-hidden="true" />}
                    </button>
                    <button type="button" className="icon-btn" onClick={onClose} aria-label={`Close ${title}`} title="Close">
                        <X size={16} aria-hidden="true" />
                    </button>
                </span>
            </div>

            {/* Minimized: only the header shows. Ticked players live in state, so nothing is lost. */}
            {!minimized && (
            <div className="invite-body">
                <p className="invite-subtitle">Choose who to invite.</p>

                <ul className="invite-list">
                    <li>
                        {/* Ticks or clears everyone; shows "partly ticked" when only some players are invited. */}
                        <label className="invite-row invite-row-all">
                            <input
                                type="checkbox"
                                className="invite-checkbox"
                                checked={allInvited}
                                ref={(el) => {
                                    if (el) el.indeterminate = invited.size > 0 && !allInvited;
                                }}
                                onChange={() => setInvited(allInvited ? new Set() : new Set(invitable.map((p) => p.name)))}
                            />
                            <span className="invite-name">Invite all</span>
                            <span className="invite-meta">{invitable.length} players</span>
                        </label>
                    </li>
                    {byName(players).map((item) => (
                        <li key={item.name}>
                            <label className={`invite-row ${jailed(item) ? "is-jailed" : ""}`} title={jailed(item) ? "In jail: can't join a sitdown" : undefined}>
                                <input
                                    type="checkbox"
                                    className="invite-checkbox"
                                    checked={invited.has(item.name) && !jailed(item)}
                                    disabled={jailed(item)}
                                    onChange={() => toggle(item.name)}
                                />
                                <span className="invite-name">{item.name}</span>
                                <span className="invite-meta">
                                    {jailed(item) ? "In jail" : `${propertiesOf(item.id).length} ${propertiesOf(item.id).length === 1 ? "property" : "properties"}`}
                                </span>
                            </label>
                        </li>
                    ))}
                </ul>

                {error && <p className="invite-hint is-warning" role="status">{error}</p>}
                {!enoughInvited && (
                    <p className={`invite-hint ${invited.size > 0 ? "is-warning" : ""}`} role="status">
                        At least {MIN_SITDOWN_PLAYERS} required for a sitdown
                    </p>
                )}

                <div className="invite-actions">
                    <button type="button" className="invite-btn" disabled={!enoughInvited}>
                        Invite{invited.size > 0 ? ` (${invited.size})` : ""}
                    </button>
                    <button
                        type="button"
                        className="invite-btn invite-btn-primary"
                        disabled={!enoughInvited}
                        onClick={async () => {
                            const result = await onBegin(invitable.filter((p) => invited.has(p.name)));
                            if (!result.ok) return setError(result.error);
                            setError(null);
                            setInvited(new Set()); // fresh list next time this invite opens
                        }}
                    >
                        Begin
                    </button>
                </div>
            </div>
            )}
        </div>
    );
}
