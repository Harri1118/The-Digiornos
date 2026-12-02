import { useEffect, useState } from "react";
import { Copy, Share2 } from "lucide-react";
import { inviteUrl } from "@/online/invite";

const COPIED_MS = 2000;

// The lobby's invite link (<site>/lobby/<id>): shown, "Copy invite link", and the device's share
// sheet where there is one (navigator.share: phones, some desktop browsers).
export default function InviteLink({ gameId }: { gameId: string }) {
  const url = inviteUrl(window.location.origin, gameId);
  const [note, setNote] = useState<string | null>(null);
  const canShare = typeof navigator.share === "function";

  useEffect(() => {
    if (!note) return;
    const id = setTimeout(() => setNote(null), COPIED_MS);
    return () => clearTimeout(id);
  }, [note]);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(url);
      setNote("Link copied.");
    } catch {
      setNote("Couldn't copy: select the link and copy it.");
    }
  };
  const share = async () => {
    try {
      await navigator.share({ title: "The DiGiornos", text: "Join my game of The DiGiornos", url });
    } catch {
      // closed the sheet, or sharing refused: nothing to say
    }
  };

  return (
    <section className="menu-fieldset" aria-labelledby="lobby-invite">
      <h3 id="lobby-invite" className="menu-label">
        Invite players
      </h3>
      <input className="menu-input invite-url" value={url} readOnly aria-label="Invite link" onFocus={(e) => e.currentTarget.select()} />
      <div className="invite-actions">
        <button type="button" className="menu-btn" onClick={() => void copy()}>
          <Copy size={16} aria-hidden="true" /> Copy invite link
        </button>
        {canShare && (
          <button type="button" className="menu-btn" onClick={() => void share()}>
            <Share2 size={16} aria-hidden="true" /> Share
          </button>
        )}
        {note && (
          <span className="menu-hint" role="status">
            {note}
          </span>
        )}
      </div>
    </section>
  );
}
