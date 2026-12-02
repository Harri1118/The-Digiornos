import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { AgentsView, claudeCodeCommand, desktopConfig, mcpUrl, type McpStatus } from "./agentsPage";
import { TOOL_GROUPS } from "./tools";

const URL = mcpUrl("https://backend.example.com");
const render = (status: McpStatus, url = URL) =>
  renderToStaticMarkup(<AgentsView status={status} url={url} characters={[{ id: "tony-soprano", name: "Anthony Soprano" }]} />);
// The text React rendered, quotes unescaped.
const text = (html: string) => html.replaceAll("&quot;", '"').replaceAll("&#x27;", "'").replaceAll("&amp;", "&");

test("MCP on: says agents are enabled", () => {
  const html = text(render("on"));
  expect(html).toContain("Agents are currently enabled.");
  expect(html).not.toContain("switched off");
});

test("MCP off: says the admin switched agents off, and that they can't join", () => {
  const html = text(render("off"));
  expect(html).toContain("Agents are switched off by the server admin.");
  expect(html).toContain("can't register or join a game");
  expect(html).not.toContain("currently enabled");
});

test("still checking, or the server unreachable", () => {
  expect(text(render("checking"))).toContain("Checking whether agents are enabled");
  expect(text(render("unreachable"))).toContain("Can't reach the game server");
});

test("the configs use the backend's /mcp URL", () => {
  expect(URL).toBe("https://backend.example.com/mcp");
  expect(claudeCodeCommand(URL)).toBe("claude mcp add --transport http digiornos https://backend.example.com/mcp");
  expect(JSON.parse(desktopConfig(URL))).toEqual({
    mcpServers: { digiornos: { command: "npx", args: ["-y", "mcp-remote", "https://backend.example.com/mcp"] } },
  });
  const html = text(render("on"));
  expect(html).toContain(claudeCodeCommand(URL));
  expect(html).toContain(desktopConfig(URL));
  expect(html).toContain("session_token");
});

test("a non-public URL warns that Desktop's custom connector can't reach it", () => {
  expect(text(render("on"))).not.toContain("isn't a public https address");
  expect(text(render("on", "http://localhost:8080/mcp"))).toContain("isn't a public https address");
});

test("lists every tool and the characters", () => {
  const html = text(render("on"));
  for (const g of TOOL_GROUPS) for (const t of g.tools) expect(html).toContain(`<code>${t.name}</code>`);
  expect(html).toContain("Anthony Soprano <code>tony-soprano</code>");
});
