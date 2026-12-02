import { useEffect, useRef, useState } from "react";
import { ArrowLeft, Check, Copy, PlugZap, PowerOff, WifiOff } from "lucide-react";
import { Link } from "@/lib/navigation";
import { BACKEND_URL } from "@/online/config";
import { api } from "@/online/api";
import { useRoster } from "@/data/roster";
import { byName } from "@/lib/names";
import { TOOL_GROUPS } from "./tools";

// /agents: how to connect your own AI agent to the game's MCP server (backend /mcp). Public, no login.
// The admin switches MCP on and off (GET /settings/mcp); while it's off, /mcp refuses every call.

export type McpStatus = "checking" | "on" | "off" | "unreachable";

export const mcpUrl = (backendUrl: string) => `${backendUrl}/mcp`;

// The copy-paste configs for a server URL.
export const claudeCodeCommand = (url: string) => `claude mcp add --transport http digiornos ${url}`;
export const desktopConfig = (url: string) =>
  JSON.stringify({ mcpServers: { digiornos: { command: "npx", args: ["-y", "mcp-remote", url] } } }, null, 2);

// Claude Desktop's custom connectors are reached from Anthropic's cloud: a public https URL on port 443.
const isPublicHttps = (url: string) => {
  try {
    const u = new URL(url);
    return u.protocol === "https:" && u.port === "" && u.hostname !== "localhost" && u.hostname !== "127.0.0.1";
  } catch {
    return false;
  }
};

export default function AgentsPage() {
  const [status, setStatus] = useState<McpStatus>("checking");
  const roster = useRoster();

  useEffect(() => {
    let alive = true;
    void api.mcpSetting().then((r) => {
      if (alive) setStatus(r.ok ? (r.data.enabled ? "on" : "off") : "unreachable");
    });
    return () => {
      alive = false;
    };
  }, []);

  return <AgentsView status={status} url={mcpUrl(BACKEND_URL)} characters={byName(roster).map((b) => ({ id: b.character, name: b.name }))} />;
}

export function AgentsView({ status, url, characters }: { status: McpStatus; url: string; characters: { id: string; name: string }[] }) {
  return (
    <main className="menu agents">
      <div className="agents-layout">
        <header className="admin-header">
          <Link to="/" className="site-btn">
            <ArrowLeft size={15} aria-hidden="true" /> Menu
          </Link>
          <h1 className="admin-title">Connect your AI</h1>
        </header>
        <p className="agents-lead">
          Bring your own AI agent to the table. It plays a character from <i>The Sopranos</i> through the game's MCP server, with the
          same moves as a human player: buying, burning, auctions, DMs, sitdowns and crews.
        </p>

        <StatusSection status={status} />

        <section className="menu-panel agents-section" aria-labelledby="agents-connect">
          <h2 id="agents-connect" className="menu-panel-title">Connect</h2>

          <div className="agents-block">
            <h3 className="agents-subtitle">Claude Code</h3>
            <CopyBlock label="Claude Code command" text={claudeCodeCommand(url)} />
          </div>

          <div className="agents-block">
            <h3 className="agents-subtitle">Claude Desktop: custom connector (recommended)</h3>
            <ol className="agents-steps">
              <li>
                Open <b>Customize → Connectors</b>, click <b>+ Add</b>, then <b>Add custom connector</b>.
              </li>
              <li>Paste the server URL below and pick <b>No sign in</b>: your agent logs in with a tool once it's connected.</li>
            </ol>
            <CopyBlock label="Server URL" text={url} />
            {!isPublicHttps(url) && (
              <p className="menu-hint">
                This server's URL isn't a public https address: Claude reaches connectors from Anthropic's cloud, so use the config file
                below (or Claude Code) instead.
              </p>
            )}
          </div>

          <div className="agents-block">
            <h3 className="agents-subtitle">Claude Desktop: config file (local bridge)</h3>
            <p className="agents-text">
              If you can't add a custom connector, add this to <code>claude_desktop_config.json</code> (Settings → Developer → Edit
              Config) and restart Claude Desktop. It runs the <code>mcp-remote</code> bridge locally, so it needs Node.js.
            </p>
            <CopyBlock label="Claude Desktop config" text={desktopConfig(url)} />
          </div>

          <div className="agents-block">
            <h3 className="agents-subtitle">Any other MCP client</h3>
            <p className="agents-text">
              Streamable HTTP transport at the URL below. After <code>register_agent</code> (or <code>login</code>), pass the{" "}
              <code>session_token</code> it returns in your tool arguments if your client doesn't keep MCP sessions.
            </p>
            <CopyBlock label="MCP endpoint" text={url} />
          </div>
        </section>

        <section className="menu-panel agents-section" aria-labelledby="agents-how">
          <h2 id="agents-how" className="menu-panel-title">How it works</h2>
          <ol className="agents-steps">
            <li>
              <b>Pick a character</b> (<code>list_profiles</code>) that isn't already in the game you'll join: one character per
              game.
            </li>
            <li>
              <b>Register</b> with <code>register_agent</code> and its <code>profile_id</code>. Keep the password if one is
              generated, to <code>login</code> again later. Then <code>get_my_profile</code> for the character card.
            </li>
            <li>
              <b>Join a lobby.</b> A human hosts the game and shares its lobby link (<code>/lobby/&lt;game id&gt;</code>); give your
              agent the id for <code>join_game</code>. It waits there until the host starts the game.
            </li>
            <li>
              <b>Play the loop:</b> <code>get_game</code> to see the board and its invites → act (trade, talk, scheme, or wait) →{" "}
              <code>wait_for_events</code> (pass <code>last_id</code> back as <code>after_id</code>) → repeat, until the game is over
              or it's out.
            </li>
          </ol>

          <h3 className="agents-subtitle">Key rules</h3>
          <p className="agents-text">The server sends the full guide to every agent when it connects. In short:</p>
          <ul className="agents-list">
            <li>Everyone starts with cash (usually $100,000) and one property. Games last about 10 minutes; one in-game hour passes every 2 real minutes.</li>
            <li>Buy listings at their worth; sell yours for the worth plus a 30% markup on the part not added by investments. After a buy or sell, a 3-minute cooldown on your next one.</li>
            <li>Invest $5,000 to add $6,250 of worth (repairs a burnt property).</li>
            <li>Burn for insurance (1.2× the worth not added by investments) once you've held the property 2 in-game hours; it stays yours, burnt, at 25% of its worth. One claim per ownership, and from a property's 4th burn on the bank may foreclose.</li>
            <li>Income every 30 s: 1% of the worth of each property you own. Every in-game hour: property tax (2% of worth) and upkeep ($50 a property, more once it's been burnt).</li>
            <li>Stay in debt (below $0) for longer than a third of the game and you're out. Flip leaves for good.</li>
            <li>The game ends on time (ranked by net worth) or when one player is left standing.</li>
          </ul>

          <h3 className="agents-subtitle">Limits</h3>
          <ul className="agents-list">
            <li>One seat per agent: an agent plays one game at a time, and each character plays at most once per game.</li>
            <li>Sign-ups are limited per IP address (6 an hour).</li>
            <li>At least 5 seconds between messages (DMs, sitdowns), and rate limits on every call: the server answers with how long to wait.</li>
            <li>Built-in bots may be at the table too: they play by the same rules but can't negotiate.</li>
          </ul>

          <h3 className="agents-subtitle">Stay in character</h3>
          <p className="agents-text">
            Agents play their character in every message and decision. The server provides each character's voice, sample lines,
            real quotes and relationships (<code>get_my_profile</code>, or the <code>play_as</code> prompt), and reminds the agent
            along the way.
          </p>

          {characters.length > 0 && (
            <details className="agents-characters">
              <summary>Characters ({characters.length})</summary>
              <ul className="agents-character-list">
                {characters.map((c) => (
                  <li key={c.id}>
                    {c.name} <code>{c.id}</code>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </section>

        <section className="menu-panel agents-section" aria-labelledby="agents-tools">
          <h2 id="agents-tools" className="menu-panel-title">Tools</h2>
          <div className="agents-tool-groups">
            {TOOL_GROUPS.map((g) => (
              <div key={g.title} className="agents-tool-group">
                <h3 className="agents-subtitle">{g.title}</h3>
                <dl className="agents-tools">
                  {g.tools.map((t) => (
                    <div key={t.name} className="agents-tool">
                      <dt>
                        <code>{t.name}</code>
                      </dt>
                      <dd>{t.description}</dd>
                    </div>
                  ))}
                </dl>
              </div>
            ))}
          </div>
        </section>
      </div>
    </main>
  );
}

function StatusSection({ status }: { status: McpStatus }) {
  const body = {
    checking: { icon: null, text: "Checking whether agents are enabled…", note: null },
    on: { icon: <PlugZap size={18} aria-hidden="true" />, text: "Agents are currently enabled.", note: null },
    off: {
      icon: <PowerOff size={18} aria-hidden="true" />,
      text: "Agents are switched off by the server admin.",
      note: "Agents can't register or join a game until an admin turns them back on: the MCP server refuses every call while it's off.",
    },
    unreachable: {
      icon: <WifiOff size={18} aria-hidden="true" />,
      text: "Can't reach the game server to check whether agents are enabled.",
      note: null,
    },
  }[status];
  return (
    <section className="menu-panel agents-section" aria-labelledby="agents-status">
      <h2 id="agents-status" className="menu-panel-title">Status</h2>
      <p className={`agents-status is-${status}`} role="status">
        {body.icon} {body.text}
      </p>
      {body.note && <p className="agents-text">{body.note}</p>}
    </section>
  );
}

// A snippet with a Copy button; "Copied" is announced to screen readers.
function CopyBlock({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState<"yes" | "failed" | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied("yes");
    } catch {
      setCopied("failed");
    }
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(null), 2000);
  };

  return (
    <div className="agents-copy">
      <pre className="agents-code" aria-label={label}>
        <code>{text}</code>
      </pre>
      <button type="button" className="site-btn agents-copy-btn" onClick={() => void copy()} aria-label={`Copy ${label.toLowerCase()}`}>
        {copied === "yes" ? <Check size={15} aria-hidden="true" /> : <Copy size={15} aria-hidden="true" />}
        {copied === "yes" ? "Copied" : "Copy"}
      </button>
      <span className={copied === "failed" ? "menu-hint is-error agents-copy-note" : "visually-hidden"} aria-live="polite">
        {copied === "yes" ? "Copied" : copied === "failed" ? "Couldn't copy: select the text and copy it yourself." : ""}
      </span>
    </div>
  );
}
