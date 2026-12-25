// From Paseo 0.22.4, packages/server/src/server/agent/agent-mcp.e2e.test.ts ("agent MCP protocol
// negotiation"). Changed: the requests are written by hand instead of with the protocol's own client,
// so what that client sends for each way to begin is spelled out here. The last test is new.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { type Fields, INITIALIZE, owner, type Tools } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const NEWER = "2026-07-28";
const ABOUT = {
  "io.modelcontextprotocol/protocolVersion": NEWER,
  "io.modelcontextprotocol/clientInfo": INITIALIZE.clientInfo,
  "io.modelcontextprotocol/clientCapabilities": {},
};
const SERVER = { "io.modelcontextprotocol/serverInfo": { name: "agent-mcp", version: "2.0.0" } };

let ctx: DaemonTestContext;
let tools: Tools;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
  tools = await owner(ctx.daemon);
});

afterEach(() => ctx.cleanup());

function ask(method: string, params: Fields = {}, signal?: AbortSignal): Promise<Response> {
  const headers: Record<string, string> = { "mcp-protocol-version": NEWER, "mcp-method": method };
  if (typeof params.name === "string") headers["mcp-name"] = params.name;
  return tools.ask(method, { ...params, _meta: ABOUT }, { headers, ...(signal && { signal }) });
}

async function result(method: string, params?: Fields): Promise<Fields> {
  const response = await ask(method, params);
  expect(response.status).toBe(200);
  expect(response.headers.get("content-type")).toBe("application/json");
  const { result } = (await response.json()) as { result: Fields };
  expect(result).toMatchObject({ resultType: "complete", _meta: SERVER });
  return result;
}

const names = (list: Fields) => (list.tools as { name: string }[]).map(({ name }) => name);

test("a client pinned to 2026-07-28 lists and calls tools", async () => {
  expect(names(await result("tools/list"))).toEqual(
    expect.arrayContaining(["create_agent", "update_agent"]),
  );
  const called = await result("tools/call", { name: "list_workspaces", arguments: {} });
  expect(called.structuredContent).toMatchObject({ workspaces: [] });
}, 30_000);

test("an auto-negotiating client settles on 2026-07-28 without transport errors", async () => {
  const found = await result("server/discover");
  expect(found.supportedVersions).toEqual([NEWER]);
  expect(found.capabilities).toEqual({ tools: { listChanged: true } });
  const called = await result("tools/call", { name: "list_workspaces", arguments: {} });
  expect(called.structuredContent).toMatchObject({ workspaces: [] });

  const log = () => readFile(join(ctx.daemon.paseoHome, "daemon.log"), "utf8");
  expect(await log()).not.toContain("Agent MCP transport error");
  // The log does tell of such an error.
  const { "io.modelcontextprotocol/clientCapabilities": _, ...half } = ABOUT;
  expect((await tools.ask("tools/list", { _meta: half })).status).toBe(400);
  await expect.poll(log).toContain("Agent MCP transport error");
}, 30_000);

test("a legacy client still initializes over a 2025 protocol version", async () => {
  const response = await tools.ask("initialize", { ...INITIALIZE, protocolVersion: "2025-11-25" });
  const text = await response.text();
  const { result } = JSON.parse(text.split("data: ")[1]!) as { result: Fields };
  expect(result.protocolVersion).toMatch(/^2025-/);
  expect(await tools.names()).toEqual(expect.arrayContaining(["create_agent", "update_agent"]));
  expect(await tools.use("list_workspaces")).toMatchObject({ workspaces: [] });
}, 30_000);

test("a client that listens for changes stays connected, also while it hears nothing", async () => {
  const leaving = new AbortController();
  const notifications = { toolsListChanged: true, promptsListChanged: true };
  const response = await ask("subscriptions/listen", { notifications }, leaving.signal);
  expect(response.headers.get("content-type")).toBe("text/event-stream");
  const reader = response.body!.pipeThrough(new TextDecoderStream()).getReader();
  const first = (await reader.read()).value!;
  expect(JSON.parse(first.split("data: ")[1]!)).toEqual({
    jsonrpc: "2.0",
    method: "notifications/subscriptions/acknowledged",
    params: {
      notifications: { toolsListChanged: true },
      _meta: { "io.modelcontextprotocol/subscriptionId": 1 },
    },
  });
  expect((await reader.read()).value).toBe(": keepalive\n\n");
  leaving.abort();
  await reader.closed.catch(() => {});
  expect(await tools.status()).toBe(200);
}, 30_000);
