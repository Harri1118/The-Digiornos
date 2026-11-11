import { useState } from "react";
import { Gavel, MessageCircle, Users, CalendarCheck } from "lucide-react";
import { useGame } from "@/context/gameContext";
import { useOnline, type OnlineResult } from "@/online/onlineContext";
import { compareNames } from "@/lib/names";

type Props = {
  onOpenChat: (playerName: string) => void;
  onOpenAuction: (propertyId: number) => void;
};

// Online: everything waiting for my answer, in one place at the top of the left panel: DM requests
// (with their pitch), sitdown invites, crew invites (a merge says so), and auction invites. Each
// answer shows the server's message or error.
export default function Requests({ onOpenChat, onOpenAuction }: Props) {
  const game = useGame();
  const online = useOnline()!;
  const [feedback, setFeedback] = useState<{ id: string; ok: boolean; text: string } | null>(null);
  const nameOf = (id: string) => game.getPlayer(id)?.name ?? "Someone";
  const names = (ids: string[]) => {
    const list = ids.map(nameOf).sort(compareNames);
    return list.length > 1 ? `${list.slice(0, -1).join(", ")} and ${list.at(-1)}` : (list[0] ?? "");
  };
  // A sitdown's other invitees (not the caller, not me).
  const othersIn = (s: { caller_player_id: string; members: { player_id: string }[] }) =>
    s.members.map((m) => m.player_id).filter((id) => id !== s.caller_player_id && id !== online.meId);
  const answer = async (id: string, run: () => Promise<OnlineResult>, after?: () => void) => {
    const r = await run();
    setFeedback({ id, ok: r.ok, text: r.ok ? r.message : r.error });
    if (r.ok) after?.();
  };
  const { dms, sitdowns, crews } = online.invites;
  const auctionInvites = online.myAuctionInvites.map((id) => online.auctions.find((a) => a.id === id)).filter((a) => !!a);
  const count = dms.length + sitdowns.length + crews.length + auctionInvites.length;
  if (count === 0 && !feedback) return null;

  const fb = (id: string) => feedback?.id === id && <p className={`request-feedback ${feedback.ok ? "is-ok" : "is-error"}`} role="status">{feedback.text}</p>;

  return (
    <section className="requests" aria-labelledby="requests-title">
      <h3 id="requests-title" className="panel-section-label">
        Requests {count > 0 && <span className="requests-count">{count}</span>}
      </h3>
      <ul className="requests-list">
        {dms.map((r) => (
          <li key={r.thread_id} className="request">
            <MessageCircle size={15} className="request-icon" aria-hidden="true" />
            <div className="request-body">
              <p className="request-text">
                <strong>{nameOf(r.from_player_id)}</strong> wants to talk business: “{r.pitch}”
              </p>
              <div className="request-actions">
                <button type="button" className="crew-btn" onClick={() => void answer(r.thread_id, () => online.dm.answer(r.from_player_id, "accept"), () => onOpenChat(nameOf(r.from_player_id)))}>
                  Accept
                </button>
                <button type="button" className="crew-btn crew-btn-danger" onClick={() => void answer(r.thread_id, () => online.dm.answer(r.from_player_id, "decline"))}>
                  Decline
                </button>
              </div>
              {fb(r.thread_id)}
            </div>
          </li>
        ))}
        {sitdowns.map((s) => (
          <li key={s.id} className="request">
            <CalendarCheck size={15} className="request-icon" aria-hidden="true" />
            <div className="request-body">
              <p className="request-text">
                <strong>{nameOf(s.caller_player_id)}</strong> called a {s.crew_only ? "crew " : ""}sitdown with you
                {othersIn(s).length > 0 && ` and ${names(othersIn(s))}`}.
              </p>
              <div className="request-actions">
                <button type="button" className="crew-btn" onClick={() => void answer(s.id, () => online.sitdown.answer(s.id, "accept"))}>
                  Join
                </button>
                <button type="button" className="crew-btn crew-btn-danger" onClick={() => void answer(s.id, () => online.sitdown.answer(s.id, "decline"))}>
                  Decline
                </button>
              </div>
              {fb(s.id)}
            </div>
          </li>
        ))}
        {crews.map((i) => (
          <li key={i.id} className="request">
            <Users size={15} className="request-icon" aria-hidden="true" />
            <div className="request-body">
              <p className="request-text">
                <strong>{nameOf(i.from_player_id)}</strong> invites you to {i.crew_name}.{i.merge && " Accepting merges your crew into theirs."}
              </p>
              <div className="request-actions">
                <button type="button" className="crew-btn" onClick={() => void answer(i.id, () => online.answerCrewInvite(i.id, "accept"))}>
                  Accept
                </button>
                <button type="button" className="crew-btn crew-btn-danger" onClick={() => void answer(i.id, () => online.answerCrewInvite(i.id, "decline"))}>
                  Decline
                </button>
              </div>
              {fb(i.id)}
            </div>
          </li>
        ))}
        {auctionInvites.map((a) => (
          <li key={a.id} className="request">
            <Gavel size={15} className="request-icon" aria-hidden="true" />
            <div className="request-body">
              <p className="request-text">
                <strong>{nameOf(a.seller_player_id)}</strong> invites you to bid on {a.address} ({a.visibility}).
              </p>
              <div className="request-actions">
                <button type="button" className="crew-btn" onClick={() => onOpenAuction(a.bbl)}>
                  Open auction
                </button>
              </div>
            </div>
          </li>
        ))}
      </ul>
      {feedback && !count && fb(feedback.id)}
    </section>
  );
}
