import { Bot } from "lucide-react";

// Marks an AI agent playing a character (online games; the snapshot's `kind: "agent"`).
export default function AiBadge() {
  return (
    <span className="ai-badge" title="AI agent playing this character">
      <Bot size={11} aria-hidden="true" /> AI
    </span>
  );
}
