// From Paseo 0.22.4, packages/server/src/server/agent/mcp-token-auth.e2e.test.ts, mcp-parity.e2e.test.ts and
// agent-mcp.e2e.test.ts.
// The daemon is a program here, so a test sees an agent's secret where its provider gets it: in the first request to the
// stand-in for Codex. Agents come from a client, because the Rust daemon has no `create_agent` tool yet.
import { mkdtemp, readdir, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { TestDaemon, type TestDaemonOptions } from "../../support/daemon-program.ts";
import { createMessageCollector } from "../../support/message-collector.ts";
import { ownerRequest, readOwnerEndpointFromHome } from "../../support/owner-request.ts";

// Of "shared-secret".
const PASSWORD_HASH = "$2b$12$GMhF7pN4QnMlHOQXOqjd1OitKWPSmAO3FwB0PHzKtcZR/sAMryz76";
const PATH = "/_internal/mcp/agents";
const SECRET = /Bearer [\w-]{43}/;
const ACP_ECHO = path.join(import.meta.dirname, "../../stand-ins/acp-echo-fixture.cjs");
const INITIALIZE = {
  protocolVersion: "2025-03-26",
  capabilities: {},
  clientInfo: { name: "agent-tools-test", version: "1.0.0" },
};

type Fields = Record<string, unknown>;
interface ToolResult {
  content: { type: string; text: string }[];
  structuredContent?: Fields;
  isError?: boolean;
}

/** One caller of the daemon's tools. */
class Tools {
  readonly #url: string;
  readonly #init: RequestInit;

  constructor(url: string, auth: string | RequestInit = {}) {
    this.#url = url;
    this.#init = typeof auth === "string" ? { headers: { authorization: `Bearer ${auth}` } } : auth;
  }

  ask(method = "initialize", params: Fields = INITIALIZE, init: RequestInit = {}): Promise<Response> {
    return fetch(this.#url, {
      method: "POST",
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
      ...this.#init,
      ...init,
      headers: {
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
        ...(this.#init.headers as Record<string, string>),
      },
    });
  }

  async status(): Promise<number> {
    const response = await this.ask();
    await response.text();
    return response.status;
  }

  async names(): Promise<string[]> {
    const { tools } = await this.#result("tools/list", {});
    return (tools as { name: string }[]).map(({ name }) => name);
  }

  async call(name: string, args: Fields = {}): Promise<ToolResult> {
    return (await this.#result("tools/call", { name, arguments: args })) as unknown as ToolResult;
  }

  async use(name: string, args: Fields = {}): Promise<Fields> {
    const result = await this.call(name, args);
    expect(result.isError, JSON.stringify(result.content)).toBeFalsy();
    return result.structuredContent!;
  }

  async #result(method: string, params: Fields): Promise<Fields> {
    const response = await this.ask(method, params);
    expect(response.status).toBe(200);
    const text = await response.text();
    const data = text.split("\n").find((line) => line.startsWith("data: "));
    const answer = JSON.parse(data?.slice("data: ".length) ?? text) as { result?: Fields; error?: unknown };
    expect(answer.error).toBeUndefined();
    return answer.result!;
  }
}

describe("tools for agents", () => {
  const cleanups: (() => Promise<void>)[] = [];

  afterEach(async () => {
    while (cleanups.length > 0) await cleanups.pop()!();
  });

  async function start(options?: TestDaemonOptions): Promise<DaemonTestContext> {
    const context = await createDaemonTestContext(options);
    cleanups.push(context.cleanup);
    return context;
  }

  async function startAlone(options?: TestDaemonOptions): Promise<TestDaemon> {
    const daemon = await TestDaemon.start(options);
    cleanups.push(() => daemon.close());
    return daemon;
  }

  const url = (daemon: TestDaemon) => `http://127.0.0.1:${daemon.port}${PATH}`;

  async function owner(daemon: TestDaemon): Promise<Tools> {
    return new Tools(url(daemon), ownerRequest(await readOwnerEndpointFromHome(daemon.paseoHome)));
  }

  /** The server that the provider got for the newest agent. */
  function handedOver(daemon: TestDaemon): { url: string; http_headers: { Authorization: string } } | undefined {
    const opened = daemon.codex.requests("thread/start", "thread/resume").filter(({ params }) => !params.ephemeral);
    const config = opened.at(-1)!.params.config as Record<string, never> | undefined;
    return config?.["mcp_servers.paseo"];
  }

  async function agent({ client, daemon }: DaemonTestContext, more: Fields = {}) {
    const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "auto", ...more });
    const secret = handedOver(daemon)?.http_headers.Authorization.replace("Bearer ", "");
    return { id, secret: secret!, tools: new Tools(url(daemon), secret) };
  }

  test("nobody gets in without a secret, and strangers do not hear whether the tools are on", async () => {
    const open = await startAlone();
    const closed = await startAlone({ config: { daemon: { auth: { password: PASSWORD_HASH } } } });
    const off = await startAlone({ mcpEnabled: false });
    for (const daemon of [open, closed, off]) {
      expect(await new Tools(url(daemon)).status()).toBe(401);
      expect(await new Tools(url(daemon), "unknown-token").status()).toBe(401);
    }
    const local = ownerRequest(await readOwnerEndpointFromHome(open.paseoHome));
    expect(await new Tools(`http://127.0.0.1:${open.port}/mcp/agents`, local).status()).toBe(404);
    expect(await (await owner(off)).status()).toBe(404);
  });

  test("the user gets in through the private socket or with the password", async () => {
    const daemon = await startAlone({ config: { daemon: { auth: { password: PASSWORD_HASH } } } });
    for (const tools of [await owner(daemon), new Tools(url(daemon), "shared-secret")]) {
      expect(await tools.names()).toContain("list_agents");
      const wrong = await tools.ask("initialize", INITIALIZE, { method: "GET", body: undefined });
      expect(wrong.status).toBe(405);
      expect(await wrong.json()).toMatchObject({ error: { code: -32000, message: "Method not allowed" } });
    }
  });

  test("a secret belongs to one agent, and the daemon knows the agent by it", async () => {
    const context = await start({ providerOverrides: { codex: { paseoTools: { disabledTools: ["kill_agent"] } } } });
    const { daemon } = context;
    const a = await agent(context);
    expect(handedOver(daemon)).toEqual({ url: url(daemon), http_headers: { Authorization: `Bearer ${a.secret}` } });
    const b = await agent(context, { modeId: "full-access" });
    expect(a.secret).toBeTruthy();
    expect(b.secret).not.toBe(a.secret);

    expect(await new Tools(`${url(daemon)}?callerAgentId=${a.id}`, a.secret).status()).toBe(200);
    expect(await new Tools(`${url(daemon)}?callerAgentId=${b.id}`, a.secret).status()).toBe(403);

    const names = await a.tools.names();
    expect(names).toContain("update_agent");
    expect(names).toContain("set_agent_mode");
    expect(names).not.toContain("kill_agent");
    expect(await (await owner(daemon)).names()).toContain("kill_agent");

    const response = { behavior: "allow" };
    const other = await a.tools.call("respond_to_permission", { agentId: b.id, requestId: "req-1", response });
    expect(other.isError).toBe(true);
    expect(other.content[0].text).toMatch(/descendant/i);
    const reserved = await a.tools.call("update_agent", { agentId: a.id, labels: { "paseo.parent": b.id } });
    expect(reserved.isError).toBe(true);
    expect(reserved.content[0].text).toMatch(/reserved Paseo labels/i);
    const higher = await a.tools.call("set_agent_mode", { agentId: a.id, modeId: "full-access" });
    expect(higher.isError).toBe(true);
    expect(higher.content[0].text).toMatch(/mode|ceiling/i);
    const settings = { features: { approval_policy: "never" } };
    const alone = await a.tools.call("update_agent", { agentId: a.id, settings });
    expect(alone.isError).toBe(true);
  });

  test.each(["codex", "claude", "acp-echo"])("the secret of a %s agent is never saved, and clients never see it", async (provider) => {
    const root = await mkdtemp(path.join(os.tmpdir(), "agent-tools-"));
    cleanups.push(() => rm(root, { recursive: true, force: true }));
    const [asked, pids] = [path.join(root, "asked"), path.join(root, "pids")];
    const command = [process.execPath, ACP_ECHO, pids, "load", asked];
    const { client, daemon } = await start({
      claude: provider === "claude",
      providerOverrides: { "acp-echo": { extends: "acp", label: "ACP Echo", command } },
    });
    const { messages } = createMessageCollector(client);
    const { id } = await client.createAgent({ provider, cwd: daemon.workDir });
    await client.sendMessage(id, "Say hello");
    await client.waitForFinish(id, 20_000);
    await client.fetchAgent(id);
    await client.fetchAgentTimeline(id, { limit: 0 });
    await client.refreshAgent(id);
    await client.fetchAgents();
    if (provider === "acp-echo") expect(await readFile(asked, "utf8")).toMatch(SECRET);
    const seen = JSON.stringify(messages);
    expect(seen).toContain(id);
    expect(seen).not.toMatch(SECRET);
    expect(seen).not.toContain(PATH);
    const files = await readdir(daemon.paseoHome, { recursive: true, withFileTypes: true });
    for (const file of files.filter((file) => file.isFile())) {
      // A file that is being written has another name for a moment.
      const content = await readFile(path.join(file.parentPath, file.name), "latin1").catch(() => "");
      expect(content, file.name).not.toMatch(SECRET);
      if (file.name.endsWith(".json")) expect(content, file.name).not.toContain(PATH);
    }
  });

  // Not from Paseo.
  test("an ACP agent that asks the user cannot stop asking by itself", async () => {
    const root = await mkdtemp(path.join(os.tmpdir(), "agent-tools-"));
    cleanups.push(() => rm(root, { recursive: true, force: true }));
    const asked = path.join(root, "asked");
    const command = [process.execPath, ACP_ECHO, path.join(root, "pids"), "load", asked];
    const { client, daemon } = await start({
      providerOverrides: { "acp-echo": { extends: "acp", label: "ACP Echo", command } },
    });
    const change = async (providerOptions: Fields, features: Fields) => {
      const { id } = await client.createAgent({ provider: "acp-echo", cwd: daemon.workDir, providerOptions });
      const secret = (await readFile(asked, "utf8")).match(new RegExp(SECRET, "g"))!.at(-1)!.replace("Bearer ", "");
      return new Tools(url(daemon), secret).call("update_agent", { agentId: id, settings: { features } });
    };
    const refused = await change({}, { auto_accept: true });
    expect(refused.isError).toBe(true);
    expect(refused.content[0].text).toMatch(/cannot (enable|set) unattended/);
    expect((await change({}, { auto_accept: false })).isError).toBeFalsy();
    expect((await change({ auto_accept: true }, { auto_accept: true })).isError).toBeFalsy();
  });

  test("the real claude finds the tools and uses one", async () => {
    const { client, daemon } = await start({ claude: true });
    const { id } = await client.createAgent({ provider: "claude", cwd: daemon.workDir, modeId: "bypassPermissions" });
    await client.sendMessage(id, "TOOL mcp__paseo__update_agent " + JSON.stringify({ agentId: id, name: "Named itself" }));
    await client.waitForFinish(id, 20_000);
    expect((await client.fetchAgent(id))?.agent.title).toBe("Named itself");
  });

  test("the real claude can archive itself in the middle of its turn", async () => {
    const { client, daemon } = await start({ claude: true });
    const { id } = await client.createAgent({ provider: "claude", cwd: daemon.workDir, modeId: "bypassPermissions" });
    await client.sendMessage(id, `TOOL mcp__paseo__archive_agent ${JSON.stringify({ agentId: id })}`);
    await expect
      .poll(async () => (await client.fetchAgent(id))?.agent.archivedAt, { timeout: 15_000 })
      .toBeTruthy();
    expect((await client.fetchAgent(id))?.agent.status).not.toBe("running");
  });

  test("a secret ends with the agent's conversation, and the next one has another", async () => {
    const context = await start();
    const { client, daemon } = context;
    const { id, secret, tools } = await agent(context);
    await client.sendMessage(id, "Say hello");
    await client.waitForFinish(id, 10_000);
    expect(await tools.status()).toBe(200);

    expect(await (await owner(daemon)).use("kill_agent", { agentId: id })).toEqual({ success: true });
    expect(await tools.status()).toBe(401);

    await client.sendMessage(id, "Say hello");
    await client.waitForFinish(id, 10_000);
    const next = handedOver(daemon)!.http_headers.Authorization.replace("Bearer ", "");
    expect(next).not.toBe(secret);
    expect(await tools.status()).toBe(401);
    const resumed = new Tools(url(daemon), next);
    expect((await resumed.names()).length).toBeGreaterThan(0);

    await client.archiveAgent(id);
    expect(await resumed.status()).toBe(401);
    const deletable = await agent(context);
    await client.deleteAgent(deletable.id);
    expect(await deletable.tools.status()).toBe(401);
  });

  test("agents get no tools when the user turns them off", async () => {
    for (const options of [
      { mcpEnabled: false },
      { config: { daemon: { mcp: { injectIntoAgents: false } } } },
      { providerOverrides: { codex: { paseoTools: { enabled: false } } } },
    ]) {
      const context = await start(options);
      await context.client.createAgent({ provider: "codex", cwd: context.daemon.workDir });
      expect(handedOver(context.daemon)).toBeUndefined();
    }
  });

  test("update_agent, set_agent_mode and archive_agent change another agent", async () => {
    const context = await start();
    const { client, daemon } = context;
    const [a, b] = [await agent(context), await agent(context)];
    const labels = { surface: "mcp" };
    await a.tools.use("update_agent", { agentId: b.id, name: "Updated MCP Name", labels });
    const settings = { modeId: "auto-review", features: { service_tier: "flex" } };
    await a.tools.use("update_agent", { agentId: b.id.slice(0, 8), settings });
    const { status, snapshot, serverId } = await a.tools.use("get_agent_status", { agentId: b.id });
    expect({ status, serverId }).toEqual({ status: "idle", serverId: expect.stringMatching(/^srv_/) });
    expect(snapshot).toMatchObject({ title: "Updated MCP Name", labels, currentModeId: "auto-review" });

    const mode = await a.tools.use("set_agent_mode", { agentId: b.id, modeId: "auto" });
    expect(mode).toEqual({ success: true, newMode: "auto" });
    const listed = await a.tools.use("list_agents", { cwd: daemon.workDir });
    expect(listed).toMatchObject({ totalCount: 2, hasMore: false });
    const row = (listed.agents as Fields[]).find(({ agentId }) => agentId === b.id);
    expect(row).toMatchObject({ title: "Updated MCP Name", status: "idle", labels, cwd: daemon.workDir });

    await a.tools.use("archive_agent", { agentId: b.id });
    const after = await client.fetchAgent(b.id);
    expect(after?.agent.archivedAt).toBeTruthy();
    const late = await a.tools.call("set_agent_mode", { agentId: b.id, modeId: "auto" });
    expect(late.isError).toBe(true);
    expect(late.content[0].text).toBe(`Agent is archived: ${b.id}`);
  });

  test("an agent answers what the agents below it ask, and reads what they did", async () => {
    const context = await start();
    const { client } = context;
    const parent = await agent(context);
    const child = await agent(context, { labels: { "paseo.parent-agent-id": parent.id } });
    const stranger = await agent(context);
    await client.sendMessage(child.id, "Request approval to run the command `echo hi > by-child.txt`.");
    await expect
      .poll(async () => (await parent.tools.use("list_pending_permissions")).permissions, { timeout: 10_000 })
      .toHaveLength(1);
    expect(await stranger.tools.use("list_pending_permissions")).toEqual({ permissions: [] });
    const { permissions } = await parent.tools.use("list_pending_permissions");
    const [{ agentId, request }] = permissions as { agentId: string; request: { id: string } }[];
    expect(agentId).toBe(child.id);
    const answer = { agentId, requestId: request.id, response: { behavior: "allow" } };
    expect((await stranger.tools.call("respond_to_permission", answer)).isError).toBe(true);
    await parent.tools.use("respond_to_permission", answer);
    await client.waitForFinish(child.id, 10_000);
    const seen = await parent.tools.use("get_agent_activity", { agentId });
    expect(seen).toMatchObject({ agentId, currentModeId: "auto", updateCount: 3 });
    expect(seen.content).toContain("echo hi > by-child.txt");
  });

  test("an agent stops itself and others", async () => {
    const context = await start();
    const { client, daemon } = context;
    const [a, b] = [await agent(context), await agent(context)];
    expect(await a.tools.use("cancel_agent", { agentId: b.id })).toEqual({ success: false });
    const unknown = await a.tools.call("cancel_agent", { agentId: "nobody" });
    expect([unknown.isError, unknown.content[0].text]).toEqual([true, "Agent nobody not found"]);

    daemon.codex.hold("turn/completed");
    await client.sendMessage(b.id, "Run: sleep 30");
    await expect.poll(async () => (await client.fetchAgent(b.id))?.agent.status).toBe("running");
    expect(await a.tools.use("cancel_agent", { agentId: b.id })).toEqual({ success: true });

    // Its own connection may end before the answer, but the work is done.
    await a.tools.call("archive_agent", { agentId: a.id }).catch(() => undefined);
    await expect.poll(async () => (await client.fetchAgent(a.id))?.agent.archivedAt).toBeTruthy();
    expect(await a.tools.status()).toBe(401);
  });

  test("an agent hears of the agents that it follows, and its messages wait for them", { timeout: 60_000 }, async () => {
    const context = await start();
    const { client, daemon } = context;
    const lead = await agent(context, { title: "Lead" });
    const worker = await agent(context, { title: "Worker" });
    const letters = async () => {
      const { entries } = await client.fetchAgentTimeline(lead.id, { limit: 0 });
      const calls = entries.map(({ item }) => item as Fields).filter(({ type }) => type === "tool_call");
      return calls.map(({ name, detail }) => [name, (detail as { text: string }).text.split("\n\n")[0]]);
    };
    const agentId = worker.id;
    const alone = await lead.tools.call("subscribe_agent", { agentId: lead.id });
    expect([alone.isError, alone.content[0].text]).toEqual([true, "An agent cannot subscribe to itself"]);
    const { subscription, targetStatus, guidance } = await lead.tools.use("subscribe_agent", { agentId });
    expect(subscription).toEqual({ agentId, boundToParent: false, createdAt: expect.any(String) });
    expect([targetStatus, guidance]).toEqual(["idle", expect.stringContaining("currently idle")]);

    await client.sendMessage(agentId, "Say hello");
    await client.waitForFinish(agentId, 10_000);
    await expect.poll(letters, { timeout: 10_000 }).toEqual([["agent_finished", `Agent ${agentId} (Worker) finished.`]]);
    await client.waitForFinish(lead.id, 10_000);

    daemon.codex.hold("turn/completed");
    await client.sendMessage(agentId, "Run: sleep 30");
    await expect.poll(async () => (await client.fetchAgent(agentId))?.agent.status).toBe("running");
    const late = { agentId, prompt: "Too late", activeTurnBehavior: "queue" };
    const sent = await lead.tools.use("send_agent_prompt", late);
    expect(sent).toMatchObject({ success: true, deliveryStatus: "queued", activeTurnBehavior: "queue", subscribed: true });
    expect(sent.guidance).toContain("You are subscribed to this agent");
    await client.archiveAgent(agentId);
    daemon.codex.release("turn/completed");
    // Only about the message: that says that the agent is gone, too.
    const lost = `Agent ${agentId} (Worker) was archived before your queued message (${sent.messageId}) was delivered.`;
    await expect.poll(async () => (await letters()).slice(1), { timeout: 10_000 }).toEqual([["agent_closed", lost]]);
    expect(await lead.tools.use("list_agent_subscriptions")).toEqual({ subscriptions: [] });
  });
});
