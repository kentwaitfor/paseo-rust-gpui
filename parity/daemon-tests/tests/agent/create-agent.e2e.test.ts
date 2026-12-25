// Not from Paseo, except for what the comments say. Paseo's own tests of `create_agent` look into the daemon.
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { type Fields, owner, type ToolResult } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import type { TestDaemonOptions } from "../../support/daemon-program.ts";

const ACP_ECHO = path.join(import.meta.dirname, "../../stand-ins/acp-echo-fixture.cjs");
const CHILD = { title: "Child", provider: "codex/gpt-5.4-mini", initialPrompt: "Say hello" };
const PARENT = "paseo.parent-agent-id";

const text = ({ content }: ToolResult) => (JSON.parse(content[0].text) as { error: string }).error;

describe("create_agent", { timeout: 60_000 }, () => {
  const cleanups: (() => Promise<void>)[] = [];

  afterEach(async () => {
    while (cleanups.length > 0) await cleanups.pop()!();
  });

  async function start(options?: TestDaemonOptions): Promise<DaemonTestContext> {
    const context = await createDaemonTestContext(options);
    cleanups.push(context.cleanup);
    return context;
  }

  async function startWithAcp(): Promise<DaemonTestContext> {
    const root = await mkdtemp(path.join(os.tmpdir(), "create-agent-"));
    cleanups.push(() => rm(root, { recursive: true, force: true }));
    const command = [process.execPath, ACP_ECHO, path.join(root, "pids")];
    return start({ claude: true, providerOverrides: { "acp-echo": { extends: "acp", label: "ACP Echo", command } } });
  }

  async function agent({ client, daemon }: DaemonTestContext, more: Fields = {}) {
    const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "auto", ...more });
    return { id, tools: await owner(daemon, id) };
  }

  /** The new agent, after its first turn. */
  async function made({ client }: DaemonTestContext, answer: Fields) {
    const id = answer.agentId as string;
    await client.waitForFinish(id, 15_000);
    return (await client.fetchAgent(id))!.agent;
  }

  // As in "durable agent subscriptions MCP lifecycle" of agent-mcp.e2e.test.ts.
  test("a new agent works for its caller, who hears of it, unless it stands on its own", async () => {
    const context = await start();
    const { client, daemon } = context;
    const lead = await agent(context, { title: "Lead" });
    const workspaceId = (await client.fetchAgent(lead.id))!.agent.workspaceId;
    const attached = await lead.tools.use("create_agent", { ...CHILD, initialPrompt: "Run: sleep 1", labels: { team: "a" } });
    expect(attached).toMatchObject({
      type: "codex",
      status: "running",
      cwd: daemon.workDir,
      workspaceId,
      currentModeId: "auto",
      detached: false,
      subscribed: true,
      guidance: expect.stringContaining("durable subscription"),
      serverId: expect.stringMatching(/^srv_/),
    });
    const labels = { team: "a", [PARENT]: lead.id, "paseo.parent-server-id": attached.serverId };
    expect(await made(context, attached)).toMatchObject({ title: "Child", model: "gpt-5.4-mini", labels });

    const alone = await lead.tools.use("create_agent", { ...CHILD, detached: true });
    expect(alone).toMatchObject({ detached: true, subscribed: false, guidance: expect.stringContaining("not subscribed") });
    expect((await made(context, alone)).labels).toEqual({});
    const followed = await lead.tools.use("create_agent", { ...CHILD, detached: true, subscribe: true });
    expect(followed).toMatchObject({ detached: true, subscribed: true });
    const { subscriptions } = await lead.tools.use("list_agent_subscriptions");
    expect(subscriptions).toEqual([
      expect.objectContaining({ agentId: attached.agentId, boundToParent: true }),
      expect.objectContaining({ agentId: followed.agentId, boundToParent: false }),
    ]);
    const heard = async () => {
      const { entries } = await client.fetchAgentTimeline(lead.id, { limit: 0 });
      return entries.map(({ item }) => item as Fields).filter(({ name }) => name === "agent_finished").length;
    };
    await expect.poll(heard, { timeout: 15_000 }).toBe(2);
  });

  test("a new agent goes on with the options of a caller with the same provider, and is hidden like it", async () => {
    const context = await start();
    const providerOptions = { service_tier: "flex" };
    const lead = await agent(context, { providerOptions, background: true, labels: { mine: "1" } });
    const settings = { modeId: "auto-review", thinkingOptionId: "low" };
    const child = await made(context, await lead.tools.use("create_agent", { ...CHILD, settings }));
    expect(child).toMatchObject({ background: true, currentModeId: "auto-review", thinkingOptionId: "low" });
    expect(child.options).toMatchObject(providerOptions);
    expect(child.labels).not.toHaveProperty("mine");
    const seen = await made(context, await lead.tools.use("create_agent", { ...CHILD, background: false }));
    expect(seen.background).toBeFalsy();
  });

  // The first part is from create-agent-mode.e2e.test.ts.
  test("a caller has to name the mode for another provider, unless nobody watches it", async () => {
    const context = await startWithAcp();
    const { client } = context;
    const asking = await agent(context);
    const claude = { ...CHILD, provider: "claude/haiku" };
    const refused = await asking.tools.call("create_agent", claude);
    expect(refused.isError).toBe(true);
    expect(text(refused)).toBe(
      "cannot inherit mode 'auto' from caller (provider 'codex') for new agent (provider 'claude'). Pass an explicit " +
        "mode in settings.modeId. Available modes for 'claude': plan, default, acceptEdits, auto, bypassPermissions",
    );
    const wrong = await asking.tools.call("create_agent", { ...claude, settings: { modeId: "nope" } });
    expect(text(wrong)).toContain("Invalid mode 'nope' for provider 'claude'");
    expect((await client.fetchAgents()).entries).toHaveLength(1);
    const planning = await asking.tools.use("create_agent", { ...claude, settings: { modeId: "plan" } });
    expect(planning).toMatchObject({ type: "claude", currentModeId: "plan" });

    const free = await agent(context, { modeId: "full-access" });
    expect(await free.tools.use("create_agent", claude)).toMatchObject({ currentModeId: "bypassPermissions" });
    expect(await free.tools.use("set_agent_mode", { agentId: free.id, modeId: "auto" })).toMatchObject({ newMode: "auto" });
  });

  test("the user cannot start an agent in a mode that its provider does not have", async () => {
    const context = await start({ providerOverrides: { off: { extends: "codex", label: "Off", enabled: false } } });
    const { client, daemon } = context;
    const begin = (provider: string, modeId?: string) =>
      client.createAgent({ provider, cwd: daemon.workDir, title: "T", modeId }).then(
        (agent) => agent.currentModeId,
        (error: Error) => error.message,
      );
    expect(await begin("codex", "nope")).toBe(
      "Invalid mode 'nope' for provider 'codex'. Available modes: auto, auto-review, full-access",
    );
    expect(await begin("claude", "nope")).toBe(
      "Invalid mode 'nope' for provider 'claude'. Available modes: plan, default, acceptEdits, auto, bypassPermissions",
    );
    expect(await begin("off", "auto")).toBe("Provider 'off' is disabled");
    expect((await client.fetchAgents()).entries).toEqual([]);
    expect(await begin("codex", "full-access")).toBe("full-access");
  });

  test("only the ACP agents of a caller that asks nobody accept every request", async () => {
    const context = await startWithAcp();
    const acp = { ...CHILD, provider: "acp-echo/x" };
    const accepts = async (caller: Fields, settings?: Fields) => {
      const { tools } = await agent(context, caller);
      return (await made(context, await tools.use("create_agent", { ...acp, settings }))).options?.auto_accept ?? false;
    };
    const echo = (accept: boolean) => ({ provider: "acp-echo", modeId: undefined, providerOptions: { auto_accept: accept } });
    expect(await accepts({ modeId: "auto" })).toBe(false);
    expect(await accepts({ modeId: "full-access" })).toBe(true);
    expect(await accepts({ modeId: "full-access" }, { features: { auto_accept: false } })).toBe(false);
    expect(await accepts(echo(false))).toBe(false);
    expect(await accepts(echo(true))).toBe(true);
    const { tools } = await agent(context, echo(true));
    expect(await tools.use("create_agent", CHILD)).toMatchObject({ currentModeId: "full-access" });
  });

  test("a new agent works in the workspace and the folder that the caller names", async () => {
    const context = await start();
    const { client, daemon } = context;
    const lead = await agent(context);
    const workspaceId = (await client.fetchAgent(lead.id))!.agent.workspaceId;
    const sub = path.join(daemon.workDir, "sub");
    await mkdir(sub);
    const detached = { relationship: { kind: "detached" } };
    const place = async (args: Fields) => {
      const made = await lead.tools.use("create_agent", { ...CHILD, ...args });
      return [made.cwd, made.workspaceId === workspaceId, made.detached];
    };
    expect(await place({ workspaceId })).toEqual([daemon.workDir, true, false]);
    const current = { relationship: { kind: "subagent" }, workspace: { kind: "current", cwd: "sub" } };
    expect(await place(current)).toEqual([sub, true, false]);
    expect(await place({ ...detached, workspace: { kind: "existing", workspaceId, cwd: "sub" } })).toEqual([sub, true, true]);
    const source = { kind: "directory", path: "sub" };
    expect(await place({ ...detached, workspace: { kind: "create", source } })).toEqual([sub, false, true]);

    const user = await owner(daemon);
    const own = await user.use("create_agent", { ...CHILD, cwd: sub, mode: "full-access" });
    expect(own).toMatchObject({ cwd: sub, currentModeId: "full-access", detached: true, subscribed: false });
    expect(own.guidance).toMatch(/^Creation acknowledged\. Observe completion/);
  });

  test("an agent can look at the providers before it chooses one", async () => {
    const context = await startWithAcp();
    const { tools } = await agent(context);
    const { providers } = await tools.use("list_providers");
    expect(providers).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ id: "codex", enabled: true, status: "available" }),
        expect.objectContaining({ id: "acp-echo", label: "ACP Echo", modes: [] }),
      ]),
    );
    const { models } = await tools.use("list_models", { provider: "claude" });
    expect(models).toEqual(expect.arrayContaining([expect.objectContaining({ provider: "claude", isDefault: true })]));

    const inspect = async (provider: string, settings?: Fields) => {
      const { features, ...more } = await tools.use("inspect_provider", { provider, settings });
      return { ...more, features: (features as Fields[]).map(({ id, value }) => [id, value]) };
    };
    expect(await inspect("codex")).toMatchObject({ selectedModel: null, features: [] });
    const codex = { provider: "codex", label: "Codex", enabled: true, status: "available", selectedModel: "gpt-5.4" };
    expect(await inspect("codex/gpt-5.4")).toMatchObject({ ...codex, features: [["service_tier", "default"]] });
    const accepts = { features: { auto_accept: true } };
    expect(await inspect("acp-echo", accepts)).toMatchObject({ modes: [], features: [["auto_accept", true]] });
    const why = async (tool: string, args: Fields) => (await tools.call(tool, args)).content[0].text;
    expect(await why("list_models", { provider: "nobody" })).toBe("Provider nobody is not configured");
    const wrong = { provider: "codex/gpt-5.4", settings: { features: { other: 1 } } };
    expect(await why("inspect_provider", wrong)).toContain('Unrecognized key: "other"');
    expect(await why("inspect_provider", { provider: "codex/" })).toContain("provider must be provider or provider/model");
    const user = await (await owner(context.daemon)).call("inspect_provider", { provider: "codex" });
    expect(user.content[0].text).toBe("cwd is required");
  });

  test("a prompt can change the mode, also when it waits", async () => {
    const context = await start();
    const { client, daemon } = context;
    const lead = await agent(context);
    const other = await agent(context);
    const prompt = (sessionMode: string, more: Fields = {}) => ({ agentId: other.id, prompt: `In ${sessionMode}`, sessionMode, ...more });
    const now = async () => (await client.fetchAgent(other.id))!.agent;
    const said = async () => {
      const { entries } = await client.fetchAgentTimeline(other.id, { limit: 0 });
      return JSON.stringify(entries);
    };
    await lead.tools.use("send_agent_prompt", prompt("full-access"));
    await expect.poll(async () => (await now()).currentModeId).toBe("full-access");
    await expect.poll(said).toContain("In full-access");

    // It is accepted, and then nobody can deliver it.
    await lead.tools.use("send_agent_prompt", prompt("nope"));
    const user = await owner(daemon);
    const refused = await user.call("send_agent_prompt", prompt("nope"));
    expect(text(refused)).toBe('Invalid mode "nope" for codex. Valid modes are: auto, auto-review, full-access');
    expect(await user.use("send_agent_prompt", prompt("auto-review"))).toMatchObject({ disposition: "turn_started" });
    await client.waitForFinish(other.id, 15_000);
    expect((await now()).currentModeId).toBe("auto-review");
    expect(await said()).not.toContain("In nope");

    const itself = await other.tools.call("send_agent_prompt", prompt("full-access"));
    expect(text(itself)).toBe("Agent caller in mode 'auto-review' (codex) cannot set unattended mode or options for 'codex'");

    await client.sendMessage(other.id, "Run: sleep 2");
    await expect.poll(async () => (await now()).status).toBe("running");
    await user.use("send_agent_prompt", prompt("auto", { activeTurnBehavior: "queue" }));
    expect((await now()).currentModeId).toBe("auto-review");
    await expect.poll(said, { timeout: 10_000 }).toMatch(/In auto[^-]/);
    expect((await now()).currentModeId).toBe("auto");
  });

  // Paseo makes the workspace first. The person has to put it away.
  test("a new agent whose folder is missing does not start, but leaves its workspace", async () => {
    const context = await start();
    const { client, daemon } = context;
    const { tools } = await agent(context);
    const user = await owner(daemon);
    const named = async () => {
      const { entries } = await client.fetchWorkspaces();
      return entries.filter(({ name }) => name === "Say hello").map((entry) => entry.workspaceDirectory);
    };
    const gone = path.join(daemon.workDir, "gone");
    const file = path.join(daemon.workDir, "file");
    await writeFile(file, "");

    const missing = `Working directory does not exist: ${gone}`;
    expect(text(await user.call("create_agent", { ...CHILD, cwd: gone }))).toBe(missing);
    expect(await named()).toEqual([gone]);
    const source = { kind: "directory", path: "gone" };
    const place = { relationship: { kind: "detached" }, workspace: { kind: "create", source } };
    expect(text(await tools.call("create_agent", { ...CHILD, ...place }))).toBe(missing);
    expect(await named()).toEqual([gone, gone]);
    const no = `Working directory is not a directory: ${file}`;
    expect(text(await user.call("create_agent", { ...CHILD, cwd: file }))).toBe(no);
    expect((await named()).sort()).toEqual([file, gone, gone]);
    expect((await client.fetchAgents()).entries).toHaveLength(1);
  });

  test("a request that cannot be met says why, and makes no agent", async () => {
    const context = await start({ providerOverrides: { off: { extends: "codex", label: "Off", enabled: false } } });
    const { client } = context;
    const { tools } = await agent(context);
    const why = async (args: Fields) => {
      const result = await tools.call("create_agent", { ...CHILD, ...args });
      expect(result.isError).toBe(true);
      return result.content[0].text.startsWith("{") ? text(result) : result.content[0].text.split("create_agent: ")[1];
    };
    expect(await why({ provider: "codex" })).toBe("provider: provider must be provider/model, for example codex/gpt-5.4");
    expect(await why({ title: " ", initialPrompt: "" })).toBe("title: Title is required, initialPrompt: initialPrompt is required");
    expect(await why({ title: "x".repeat(61) })).toBe("title: Title must be 60 characters or fewer");
    expect(await why({ provider: "nobody/x" })).toBe("Provider nobody is not configured");
    expect(await why({ provider: "off/x" })).toBe("Provider 'off' is disabled");
    expect(await why({ workspaceId: "wks_1" })).toBe("Workspace wks_1 not found");
    expect(await why({ labels: { [PARENT]: "x" } })).toBe(`Agent callers cannot write reserved Paseo labels: ${PARENT}`);
    expect(await why({ worktreeName: "x" })).toMatch(/^Agent worktree placement was removed\./);
    expect(JSON.parse(await why({ colour: "red" }))).toEqual([
      { code: "unrecognized_keys", keys: ["colour"], path: [], message: 'Unrecognized key: "colour"' },
    ]);
    expect((await client.fetchAgents()).entries).toHaveLength(1);
  });
});
