import { useState } from "react";
import { Braces, Check, Copy } from "lucide-react";
import { useGame } from "@/context/gameContext";

// TEMPORARY (remove once the map shows the parcels): every property object as JSON, for checking the
// data. Online: the server's game properties merged with their parcel-API details; dev games: the
// local Property objects.
export default function PropertiesJson() {
  const { debugProperties, mode } = useGame();
  const text = JSON.stringify(debugProperties, null, 2);
  const [copied, setCopied] = useState(false);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard blocked (e.g. not a secure context): the text is selectable in the box.
    }
  };

  return (
    <div className="properties-json">
      <header className="properties-json-header">
        <div>
          <h2 className="scoreboard-title">
            <Braces size={18} aria-hidden="true" /> Properties JSON
          </h2>
          <p className="scoreboard-subtitle">
            {debugProperties.length} properties · {mode === "online" ? "server game state + parcel API details" : "local dev game"} · temporary
          </p>
        </div>
        <button type="button" className="site-btn" onClick={copy}>
          {copied ? <Check size={15} aria-hidden="true" /> : <Copy size={15} aria-hidden="true" />} {copied ? "Copied" : "Copy"}
        </button>
      </header>
      <pre className="properties-json-text" tabIndex={0} aria-label="Properties as JSON">{text}</pre>
    </div>
  );
}
