import { useEffect, useState } from "react";
import { Clock } from "lucide-react";

const pad = (n: number) => String(n).padStart(2, "0");

// "4:07" under an hour, "1:04:07" after.
const format = (totalSeconds: number) => {
    const h = Math.floor(totalSeconds / 3600);
    const m = Math.floor((totalSeconds % 3600) / 60);
    const s = totalSeconds % 60;
    return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
};

// Game clock counting up from when it mounts. Kept in its own component so only it
// re-renders every second, not the whole App (and the map).
export default function ElapsedTime() {
    const [startedAt] = useState(() => Date.now());
    const [seconds, setSeconds] = useState(0);

    useEffect(() => {
        const id = setInterval(() => setSeconds(Math.floor((Date.now() - startedAt) / 1000)), 1000);
        return () => clearInterval(id);
    }, [startedAt]);

    return (
        <div className="site-timer" title="Elapsed time">
            <Clock size={15} aria-hidden="true" />
            <span className="site-timer-label">Elapsed</span>
            <time className="site-timer-value" dateTime={`PT${seconds}S`}>{format(seconds)}</time>
        </div>
    );
}
