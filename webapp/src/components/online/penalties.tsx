import { useEffect, useState } from "react";
import { AlertTriangle, Receipt } from "lucide-react";
import { useOnline } from "@/online/onlineContext";

const usd = (n: number) => n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });
const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
const time = (iso: string) => new Date(iso).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

// Online, under the balance: the next hourly charge (property tax + upkeep at my current holdings,
// tasks/contracts/economy.md §2) and, while I'm in debt, how long until I'm out unless I get back above $0.
export default function PenaltySummary({ balance }: { balance: number }) {
  const online = useOnline();
  const p = online?.penalties;
  const [now, setNow] = useState(Date.now());
  const ticking = !!p && (!!p.next_charge_at || !!p.my_out_at);
  useEffect(() => {
    if (!ticking) return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [ticking]);
  if (!p) return null;

  const nextIn = p.next_charge_at ? Math.max(0, Math.ceil((Date.parse(p.next_charge_at) - now) / 1000)) : null;
  const outIn = p.my_out_at ? Math.max(0, Math.ceil((Date.parse(p.my_out_at) - now) / 1000)) : null;
  const inDebtSince = p.my_out_at ? new Date(Date.parse(p.my_out_at) - p.debt_limit_seconds * 1000).toISOString() : null;

  return (
    <>
      {outIn !== null && inDebtSince && (
        <div className="debt-warning" role="alert">
          <AlertTriangle size={16} aria-hidden="true" />
          <p>
            In debt since {time(inDebtSince)} ({usd(balance)}). You're out of the game in <strong>{clock(outIn)}</strong> unless you get back above $0: sell something.
          </p>
        </div>
      )}
      {nextIn !== null && (
        <p className="penalty-next" title={`Every in-game hour: ${Math.round(p.tax_rate_per_hour * 100)}% of each property's worth in tax, plus upkeep (${usd(p.upkeep_base_per_hour)} each, ${usd(p.upkeep_per_burn_per_hour)} more per past burn, ×${p.disrepair_upkeep_multiplier} while burnt)`}>
          <Receipt size={14} aria-hidden="true" />
          <span>
            Hour {p.next_charge_hour} charge in {clock(nextIn)}: {usd(p.my_next_tax)} tax + {usd(p.my_next_upkeep)} upkeep
          </span>
        </p>
      )}
    </>
  );
}
