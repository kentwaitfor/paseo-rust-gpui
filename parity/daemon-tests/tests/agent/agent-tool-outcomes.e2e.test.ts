// From Paseo 0.22.4, packages/server/src/server/agent/mcp-parity.e2e.test.ts and agent-mcp.e2e.test.ts. The daemon is a
// program here, and all agents use the stand-in for Codex, so what an agent got is what the stand-in was asked.
import { writeFile } from "node:fs/promises";
import path from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { type Fields, owner, type Tools, url } from "../../support/agent-tools.ts";
import type { TestDaemonOptions } from "../../support/daemon-program.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const PARENT = "paseo.parent-agent-id";
const SOON = { timeout: 10_000 };
/** A turn that goes on until there is a file with this name. */
const HELD = "Run the command `until [ -e go-on ]; do sleep 0.1; done`";
/** News of another agent is gathered for two seconds, so nothing comes after this. */
const A_WHILE = 3_000;

describe("tools for agents", { timeout: 60_000 }, () => {
  let ctx: DaemonTestContext;

  afterEach(() => ctx.cleanup());

  async function start(options?: TestDaemonOptions): Promise<void> {
    ctx = await createDaemonTestContext(options);
  }

  async function agent(title: string): Promise<{ id: string; tools: Tools }> {
    const { id } = await ctx.client.createAgent({
      provider: "codex",
      cwd: ctx.daemon.workDir,
      title,
      modeId: "full-access",
    });
    return { id, tools: await owner(ctx.daemon, id) };
  }

  async function child(tools: Tools, title: string, initialPrompt: string, more: Fields = {}): Promise<string> {
    const settings = { modeId: "full-access" };
    const wish = { title, initialPrompt, provider: "codex/gpt-5.4-mini", workspace: { kind: "current" }, settings };
    return (await tools.use("create_agent", { ...wish, ...more })).agentId as string;
  }

  const status = async (id: string) => (await ctx.client.fetchAgent(id))?.agent.status;
  const letters = (event: string) =>
    ctx.daemon.codex.prompts().filter((prompt) => prompt.includes(`event="${event}"`));

  /** What the timeline of an agent shows about another one. */
  async function shown(id: string, about: string) {
    const { entries } = await ctx.client.fetchAgentTimeline(id, { limit: 0 });
    const items = entries.map(({ item }) => item as Fields).filter(({ type }) => type === "tool_call");
    return items.filter(({ detail }) => ((detail as Fields).text as string | undefined)?.includes(about));
  }

  test.each([
    { relationship: "detached", reparent: false, notifications: 1 },
    { relationship: "subagent", reparent: false, notifications: 1 },
    { relationship: "subagent", reparent: true, notifications: 0 },
  ] as const)(
    "create_agent $relationship (reparent=$reparent) sends $notifications finish notification(s)",
    async ({ relationship, reparent, notifications }) => {
      await start();
      const { client, daemon } = ctx;
      const caller = await agent("Notification caller");
      await client.updateAgent(caller.id, { name: "Renamed caller" });
      await client.refreshAgent(caller.id);
      const id = await child(caller.tools, "Notification child", HELD, {
        relationship: { kind: relationship },
        subscribe: true,
      });
      await expect.poll(() => status(id), SOON).toBe("running");
      const labels = (await client.fetchAgent(id))!.agent.labels;
      expect(labels[PARENT]).toBe(relationship === "subagent" ? caller.id : undefined);
      if (reparent) {
        const other = await agent("Other parent");
        await client.updateAgent(id, { labels: { [PARENT]: other.id } });
      }
      await writeFile(path.join(daemon.workDir, "go-on"), "");
      await expect.poll(() => status(id), SOON).toBe("idle");
      if (notifications) await expect.poll(() => letters("finished").length, SOON).toBe(notifications);
      await new Promise((resolve) => setTimeout(resolve, A_WHILE));
      expect(letters("finished")).toHaveLength(notifications);
      for (const letter of letters("finished")) {
        expect(letter).toContain("Notification child) finished.");
        expect(letter).toContain(`source-agent-id="${id}"`);
        expect(letter).toMatch(/source-server-id="srv_\w+" source-agent-title="Notification child"/);
      }
      const first = daemon.codex.prompts().find((prompt) => prompt.includes(HELD));
      expect(first).toContain('source-agent-title="Renamed caller"');
      expect(await status(caller.id)).toBe("idle");
    },
  );

  test.each([
    ["Stop", "cancelAgent"],
    ["Reload", "refreshAgent"],
  ] as const)("%s tells the parent that a watched child was canceled", async (_action, method) => {
    await start();
    const parent = await agent("Watching parent");
    const id = await child(parent.tools, "Watched child", "Run the command `sleep 30`", {
      relationship: { kind: "subagent" },
      subscribe: true,
    });
    await expect.poll(() => status(id), SOON).toBe("running");
    await ctx.client[method](id);
    await expect.poll(() => letters("errored").length, SOON).toBe(1);
    const [letter] = letters("errored");
    expect(letter).toContain(`Agent ${id} (Watched child) was canceled.`);
    expect(letter).not.toContain("finished.");
    expect(letter).toMatch(new RegExp(`source-agent-id="${id}" .*source-agent-title="Watched child"`));
    await new Promise((resolve) => setTimeout(resolve, A_WHILE));
    expect(await status(parent.id)).toBe("idle");
    expect([letters("errored").length, letters("finished").length]).toEqual([1, 0]);
  });

  test.each([
    { outcome: "finished", prompt: "say done and stop", expected: "idle" },
    { outcome: "errored", prompt: "Emit a turn failure.", expected: "error" },
  ])("a watched child still reports $outcome after send_agent_prompt", async ({ outcome, prompt, expected }) => {
    await start();
    const parent = await agent("Parent");
    const id = await child(parent.tools, "Follow-up child", "Say hello", {
      relationship: { kind: "subagent" },
      subscribe: false,
    });
    await ctx.client.waitForFinish(id, 10_000);
    await parent.tools.use("subscribe_agent", { agentId: id });
    await parent.tools.use("send_agent_prompt", { agentId: id, prompt });
    // The conversation shows it only once the turn began that it came with.
    await expect.poll(async () => (await shown(parent.id, id)).length, SOON).toBe(1);
    expect(await shown(parent.id, id)).toEqual([
      expect.objectContaining({
        type: "tool_call",
        callId: expect.stringMatching(/^paseo-agent-message:/),
        name: `agent_${outcome}`,
        status: "completed",
        error: null,
        detail: {
          type: "plain_text",
          label: "Follow-up child",
          text: expect.stringContaining(`${id} (Follow-up child) ${outcome}.`),
          icon: "bot",
        },
      }),
    ]);
    expect(await status(id)).toBe(expected);
  });

  test("create_agent with background initialPrompt reflects running state once the first turn starts", async () => {
    await start();
    const user = await owner(ctx.daemon);
    const wish = { cwd: ctx.daemon.workDir, title: "MCP background create", provider: "codex/gpt-5.4-mini" };
    const made = await user.use("create_agent", { ...wish, mode: "full-access", initialPrompt: "Run the command `sleep 30`" });
    expect(made).toMatchObject({ agentId: expect.any(String), status: "running" });
    expect(await user.use("get_agent_status", { agentId: made.agentId })).toMatchObject({ status: "running" });
  });

  test("create_agent propagates initial-turn start failure instead of returning success", async () => {
    await start();
    const user = await owner(ctx.daemon);
    ctx.daemon.codex.failAlways("turn/start", "Initial turn failed to start");
    const result = await user.call("create_agent", {
      cwd: ctx.daemon.workDir,
      title: "MCP start failure",
      provider: "codex/gpt-5.4-mini",
      mode: "full-access",
      initialPrompt: "Run the command `sleep 30`",
    });
    expect(result.isError).toBe(true);
    expect(JSON.stringify(result)).toContain("Initial turn failed to start");
    expect(result.structuredContent?.agentId).toBeUndefined();
  });

  test("create_agent injects a loopback MCP URL when the daemon listens on all interfaces", async () => {
    await start({ everywhere: true });
    const user = await owner(ctx.daemon);
    const wish = { cwd: ctx.daemon.workDir, title: "Wildcard MCP", provider: "codex/gpt-5.4-mini" };
    await user.use("create_agent", { ...wish, mode: "full-access", initialPrompt: "reply with done and stop" });
    const opened = ctx.daemon.codex.requests("thread/start").filter(({ params }) => !params.ephemeral);
    const config = opened.at(-1)!.params.config as Fields;
    expect(config["mcp_servers.paseo"]).toMatchObject({ url: url(ctx.daemon) });
  });
});
