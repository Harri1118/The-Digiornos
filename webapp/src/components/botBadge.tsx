import { Cpu } from "lucide-react";

// Marks a built-in bot: a player the server runs by simple rules, no LLM (online games; the
// snapshot's `kind: "bot"`). Next to AiBadge wherever players are listed.
export default function BotBadge() {
  return (
    <span className="ai-badge bot-badge" title="Built-in bot run by the server">
      <Cpu size={11} aria-hidden="true" /> Bot
    </span>
  );
}
