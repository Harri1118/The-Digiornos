import { expect, test } from "bun:test";
import { join } from "node:path";
import { TOOL_GROUPS } from "./tools";

// The page's tool list must match the backend's MCP tools: every `async fn <name>(` that follows a
// #[tool] / #[tool(...)] attribute in backend/src/mcp/tools.rs (not #[tool_router]).
async function backendToolNames(): Promise<string[]> {
  const source = await Bun.file(join(import.meta.dir, "../../../backend/src/mcp/tools.rs")).text();
  const names: string[] = [];
  for (const m of source.matchAll(/#\[tool[(\]][\s\S]*?async fn (\w+)\(/g)) names.push(m[1]!);
  return names;
}

const listed = TOOL_GROUPS.flatMap((g) => g.tools.map((t) => t.name));

test("the backend's tools.rs parses to a plausible tool list", async () => {
  const names = await backendToolNames();
  expect(names.length).toBeGreaterThan(30);
  expect(names).toContain("register_agent");
  expect(names).toContain("wait_for_events");
});

test("the /agents page lists exactly the backend's MCP tools", async () => {
  const backend = await backendToolNames();
  expect([...listed].sort()).toEqual([...backend].sort());
});

test("no tool is listed twice, and every one has a description", () => {
  expect(new Set(listed).size).toBe(listed.length);
  for (const g of TOOL_GROUPS) for (const t of g.tools) expect(t.description.length).toBeGreaterThan(0);
});
