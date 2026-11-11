import { useEffect, useState } from "react";
import { Clock, Hourglass } from "lucide-react";

const pad = (n: number) => String(n).padStart(2, "0");

// "4:07" under an hour, "1:04:07" after.
const format = (totalSeconds: number) => {
    const h = Math.floor(totalSeconds / 3600);
    const m = Math.floor((totalSeconds % 3600) / 60);
    const s = totalSeconds % 60;
    return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
};

// The current time, ticking every second while `running`. Each clock is its own small component so
// only it re-renders every second, not the whole App (and the map).
function useNow(running: boolean) {
    const [now, setNow] = useState(() => Date.now());
    useEffect(() => {
        if (!running) return;
        const id = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(id);
    }, [running]);
    return now;
}

// Game clock counting up from the game's start (stored, so a reload keeps it); stops when the game
// ends. A dev game that hasn't started (startedAt null) shows "Offline", not counting.
export default function ElapsedTime({ startedAt, stoppedAt }: { startedAt: number | null; stoppedAt?: number }) {
    const now = useNow(startedAt !== null && stoppedAt === undefined);
    if (startedAt === null) {
        return (
            <div className="site-timer site-timer-offline" title="The game hasn't started yet">
                <Clock size={15} aria-hidden="true" />
                <span className="site-timer-label">Offline</span>
            </div>
        );
    }
    const seconds = Math.max(0, Math.floor(((stoppedAt ?? now) - startedAt) / 1000));

    return (
        <div className="site-timer" title="Elapsed time">
            <Clock size={15} aria-hidden="true" />
            <span className="site-timer-label">Elapsed</span>
            <time className="site-timer-value" dateTime={`PT${seconds}S`}>{format(seconds)}</time>
        </div>
    );
}

// Countdown to the end of the game ("Ends in 7:42"); "Ended" once it's over.
export function TimeLeft({ endsAt, over }: { endsAt: number; over: boolean }) {
    const now = useNow(!over);
    const seconds = over ? 0 : Math.max(0, Math.ceil((endsAt - now) / 1000));
    // The last minute is highlighted.
    const urgent = !over && seconds <= 60;

    return (
        <div className={`site-timer ${urgent ? "site-timer-urgent" : ""}`} title="Time left in the game">
            <Hourglass size={15} aria-hidden="true" />
            {over ? (
                <span className="site-timer-label">Ended</span>
            ) : (
                <>
                    <span className="site-timer-label">Ends in</span>
                    <time className="site-timer-value" dateTime={`PT${seconds}S`}>{format(seconds)}</time>
                </>
            )}
        </div>
    );
}
