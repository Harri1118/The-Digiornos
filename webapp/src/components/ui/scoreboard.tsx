import { House, Trophy } from "lucide-react";
import type { Player } from "@/entities/player/player";
import { useProperties } from "@/context/gameContext";
import { isJailed, standings, type GameOver } from "@/game/rules";
import { Link } from "@/lib/navigation";
import { AvatarContent } from "../playerAvatar";

type ScoreboardProps = {
    players: Player[];
    // The current player, whose row is highlighted.
    meId: string;
    // Once the game is over this is the final standings: winner marked, and the way back to the menu.
    over?: GameOver;
};

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

const ordinal = (n: number) => {
    const suffix = n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10] ?? "th";
    return `${n}${suffix}`;
};

// Modal body: ranks every player by net worth (cash + portfolio; rules.standings).
export default function Scoreboard({ players, meId, over }: ScoreboardProps) {
    const { properties } = useProperties();
    const rows = standings(players, properties);
    const flipped = over?.reason === "flipped";
    const myRank = rows.find((r) => r.player.id === meId)?.rank;

    return (
        <div className="scoreboard">
            <header>
                <h2 className="scoreboard-title">
                    <Trophy size={18} aria-hidden="true" /> {over ? "Final standings" : "Scoreboard"}
                </h2>
                <p className="scoreboard-subtitle">
                    {over
                        ? `${flipped ? "You flipped: you're out of the game." : "Time's up: the game is over."} You finished ${ordinal(myRank ?? rows.length)} of ${rows.length}, ranked by net worth (cash + portfolio).`
                        : "Ranked by net worth (cash + portfolio)"}
                </p>
            </header>

            {/* Scrolls sideways on narrow screens instead of overflowing the modal */}
            <div className="scoreboard-scroll">
                <table className="scoreboard-table">
                    <thead>
                        <tr>
                            <th scope="col">#</th>
                            <th scope="col">Player</th>
                            <th scope="col" className="num">Properties</th>
                            <th scope="col" className="num">Portfolio</th>
                            <th scope="col" className="num">Cash</th>
                            <th scope="col" className="num">Net worth</th>
                        </tr>
                    </thead>
                    <tbody>
                        {rows.map((r) => {
                            const isMe = r.player.id === meId;
                            return (
                                <tr key={r.player.id} className={isMe ? "is-me" : undefined}>
                                    <td className={`scoreboard-rank ${r.rank === 1 ? "is-first" : ""}`}>{over ? ordinal(r.rank) : r.rank}</td>
                                    <th scope="row" className="scoreboard-name">
                                        <span className="scoreboard-avatar other-player-avatar other-player-avatar-opponent" aria-hidden="true">
                                            <AvatarContent player={r.player} />
                                        </span>
                                        {r.player.name}
                                        {isMe && <span className="scoreboard-you">You</span>}
                                        {over && r.rank === 1 && <span className="scoreboard-winner">Winner</span>}
                                        {isMe && flipped && <span className="scoreboard-jailed">Flipped</span>}
                                        {isJailed(r.player) && <span className="scoreboard-jailed">Jailed</span>}
                                    </th>
                                    <td className="num">{r.properties}</td>
                                    <td className="num">{formatUSD(r.portfolio)}</td>
                                    <td className="num">{formatUSD(r.player.balance)}</td>
                                    <td className="num scoreboard-net">{formatUSD(r.netWorth)}</td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </div>

            {over && (
                <div className="scoreboard-actions">
                    <Link to="/" className="menu-btn menu-btn-primary">
                        <House size={18} aria-hidden="true" /> Back to menu
                    </Link>
                </div>
            )}
        </div>
    );
}
