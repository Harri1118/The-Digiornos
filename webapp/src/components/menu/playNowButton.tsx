import { useState } from "react";
import { Zap } from "lucide-react";
import { navigate } from "@/lib/navigation";
import { playNow, useSession } from "@/online/session";

// "Play now": one click to a game against 3 bots (POST /games/quick), started, then straight to the
// map. No session: a guest account is made first (POST /auth/guest). Refusals (the guest limit, a
// guest already in a game) go to `onError`, which the menu shows in its note banner.
export default function PlayNowButton({ onError }: { onError: (message: string) => void }) {
  const session = useSession();
  const [busy, setBusy] = useState(false);
  const play = async () => {
    setBusy(true);
    const r = await playNow();
    setBusy(false);
    if (r.ok) navigate(`/game/${r.data}`);
    else onError(r.error);
  };
  return (
    <button type="button" className="menu-btn menu-btn-primary menu-btn-play" onClick={() => void play()} disabled={busy}>
      <Zap size={20} aria-hidden="true" /> {busy ? "Starting…" : "Play now"}
      <span className="menu-btn-note">{session ? "vs 3 bots · 10 min" : "vs 3 bots · 10 min · no signup"}</span>
    </button>
  );
}
