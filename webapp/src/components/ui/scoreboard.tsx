import { Trophy } from "lucide-react";
import type { Player } from "@/entities/player/player";
import { useProperties } from "@/context/gameContext";
import { isJailed } from "@/game/rules";

type ScoreboardProps = {
    players: Player[];
    // Name of the current player, whose row is highlighted.
    me: string;
};

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// Modal body: ranks every player by net worth (cash + portfolio).
export default function Scoreboard({ players, me }: ScoreboardProps) {
    const { propertiesOf } = useProperties();
    const rows = players
        .map((p) => {
            const owned = propertiesOf(p.id);
            const portfolio = owned.reduce((sum, prop) => sum + prop.worth, 0);
            return { player: p, count: owned.length, portfolio, netWorth: p.balance + portfolio };
        })
        .sort((a, b) => b.netWorth - a.netWorth || a.player.name.localeCompare(b.player.name));
    // Equal net worth shares a rank ("1, 2, 2, 4").
    const rankOf = (i: number) => rows.findIndex((r) => r.netWorth === rows[i]!.netWorth) + 1;

    return (
        <div className="scoreboard">
            <header>
                <h2 className="scoreboard-title">
                    <Trophy size={18} aria-hidden="true" /> Scoreboard
                </h2>
                <p className="scoreboard-subtitle">Ranked by net worth (cash + portfolio)</p>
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
                        {rows.map((r, i) => {
                            const rank = rankOf(i);
                            const isMe = r.player.name === me;
                            return (
                                <tr key={r.player.name} className={isMe ? "is-me" : undefined}>
                                    <td className={`scoreboard-rank ${rank === 1 ? "is-first" : ""}`}>{rank}</td>
                                    <th scope="row" className="scoreboard-name">
                                        {r.player.name}
                                        {isMe && <span className="scoreboard-you">You</span>}
                                        {isJailed(r.player) && <span className="scoreboard-jailed">Jailed</span>}
                                    </th>
                                    <td className="num">{r.count}</td>
                                    <td className="num">{formatUSD(r.portfolio)}</td>
                                    <td className="num">{formatUSD(r.player.balance)}</td>
                                    <td className="num scoreboard-net">{formatUSD(r.netWorth)}</td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </div>
        </div>
    );
}
