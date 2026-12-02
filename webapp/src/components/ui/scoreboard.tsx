import { House, Trophy } from "lucide-react";
import type { Player } from "@/entities/player/player";
import { useGame } from "@/context/gameContext";
import { isJailed, standings, type GameOver } from "@/game/rules";
import { Link, navigate } from "@/lib/navigation";
import { useOnline } from "@/online/onlineContext";
import { logOut, useSession } from "@/online/session";
import { AvatarContent } from "../playerAvatar";
import AiBadge from "../aiBadge";
import BotBadge from "../botBadge";

type ScoreboardProps = {
    players: Player[];
    // The current player, whose row is highlighted.
    meId: string;
    // Once the game is over this is the final standings: winner marked, and the way back to the menu.
    over?: GameOver;
};

const formatUSD = (n: number) =>
    n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

// The first sentence under the title once the game is over (for me).
const OVER_TEXT: Record<GameOver["reason"], string> = {
    time: "Time's up: the game is over.",
    last_standing: "Only one player is left standing: the game is over.",
    humans_out: "No human players are left: the game is over.",
    flipped: "You flipped: you're out of the game.",
    debt: "You were in debt for too long: you're out of the game.",
};

const ordinal = (n: number) => {
    const suffix = n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10] ?? "th";
    return `${n}${suffix}`;
};

// Modal body: ranks every player by net worth (cash + portfolio; rules.standings).
export default function Scoreboard({ players, meId, over }: ScoreboardProps) {
    const { properties, finalStandings } = useGame();
    // A guest's record goes with the guest account: say so at the end of an online game.
    const online = useOnline();
    const session = useSession();
    const guest = !!online && !!session?.account.guest;
    // Online, once the server has ended the game, its standings; otherwise ranked here (you marked
    // "Flipped" if you flipped).
    const rows =
        finalStandings ??
        standings(players, properties).map((r) => (r.player.id === meId && over?.reason === "flipped" ? { ...r, out: "flipped" as const } : r));
    const myRank = rows.find((r) => r.player.id === meId)?.rank;
    // You're out but the others play on: these standings aren't final yet.
    const stillRunning = !!over && !finalStandings && (over.reason === "flipped" || over.reason === "debt");

    return (
        <div className="scoreboard">
            <header>
                <h2 className="scoreboard-title">
                    <Trophy size={18} aria-hidden="true" /> {over && !stillRunning ? "Final standings" : "Scoreboard"}
                </h2>
                <p className="scoreboard-subtitle">
                    {over
                        ? `${OVER_TEXT[over.reason]} ${stillRunning ? `You're ${ordinal(myRank ?? rows.length)} of ${rows.length} for now; the others play on.` : `You finished ${ordinal(myRank ?? rows.length)} of ${rows.length}`}, ranked by net worth (cash + portfolio).`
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
                                        {r.player.isAgent && <AiBadge />}
                                        {r.player.isBot && <BotBadge />}
                                        {isMe && <span className="scoreboard-you">You</span>}
                                        {over && !stillRunning && r.rank === 1 && <span className="scoreboard-winner">Winner</span>}
                                        {r.out === "flipped" && <span className="scoreboard-jailed">Flipped</span>}
                                        {r.out === "debt" && <span className="scoreboard-jailed">Out (debt)</span>}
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

            {over && guest && (
                <p className="scoreboard-guest-note">
                    Guest results aren't kept.{" "}
                    <button type="button" className="link-btn" onClick={() => void logOut().then(() => navigate("/#register"))}>
                        Create an account to keep your record
                    </button>
                </p>
            )}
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
