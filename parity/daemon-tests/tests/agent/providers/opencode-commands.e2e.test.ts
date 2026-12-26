// The tests of the first group are after Paseo 0.22.4,
// packages/server/src/server/agent/providers/opencode-agent-commands.e2e.test.ts, and the one about reasoning is after
// packages/server/src/server/agent/opencode-reasoning.e2e.test.ts. Paseo runs them with a provider that only the tests
// have. Here a program stands in for OpenCode, so the daemon's own part for OpenCode is tested too.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";
import { createMessageCollector } from "../../../support/message-collector.ts";

let ctx: DaemonTestContext;
let root: string;
let options: { opencode: true; paseoHomeRoot: string; workDir: string };

beforeEach(async () => {
  root = mkdtempSync(path.join(tmpdir(), "opencode-commands-"));
  options = { opencode: true, paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
  ctx = await createDaemonTestContext(options);
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

const makeAgent = (more: { model?: string } = {}) =>
  ctx.client.createAgent({ provider: "opencode", cwd: ctx.daemon.workDir, modeId: "build", title: "Test", ...more });

async function ask(agentId: string, text: string): Promise<string> {
  await ctx.client.sendMessage(agentId, text);
  const state = await ctx.client.waitForFinish(agentId, 30_000);
  expect(state.status).toBe("idle");
  return state.lastMessage ?? "";
}

describe("opencode agent commands E2E", { timeout: 60_000 }, () => {
  test("lists available slash commands for an opencode agent", async () => {
    const agent = await makeAgent();
    expect(agent).toMatchObject({ provider: "opencode", status: "idle" });

    const result = await ctx.client.listCommands({ agentId: agent.id });

    expect(result.error).toBeNull();
    const short = { description: "Compact the current session", argumentHint: "", kind: "command" };
    expect(result.commands).toEqual([
      { name: "compact", ...short },
      { name: "summarize", ...short },
      { name: "help", description: "Explains itself", argumentHint: "", kind: "command" },
      { name: "greet", description: "Says hello", argumentHint: "", kind: "skill" },
    ]);
  });

  // The daemon is a program here, so a test closes an agent by a restart.
  test("listing commands resumes an explicitly closed agent", async () => {
    const agent = await makeAgent();
    await ctx.cleanup();
    ctx = await createDaemonTestContext(options);

    const result = await ctx.client.listCommands({ agentId: agent.id });

    expect(result.error).toBeNull();
    expect(result.commands.map(({ name }) => name)).toContain("help");
    expect((await ctx.client.fetchAgent(agent.id))?.agent.status).toBe("idle");
  });

  test("sendMessage executes a slash command without arguments", async () => {
    const agent = await makeAgent();
    expect(await ask(agent.id, "/help")).toBe("COMMAND help: nothing");
  });

  test("sendMessage executes a slash command with arguments", async () => {
    const agent = await makeAgent();
    expect(await ask(agent.id, "/help some-topic")).toBe("COMMAND help: some-topic");
  });

  test("sendMessage keeps unknown slash input as plain prompt text", async () => {
    const agent = await makeAgent();
    const token = `RAW_PROMPT_TOKEN_${Date.now()}`;
    expect(await ask(agent.id, `/not-a-real-command respond with exactly: ${token}`)).toBe(token);
  });

  test("returns error for non-existent agent", async () => {
    const result = await ctx.client.listCommands({ agentId: "non-existent-agent-id" });
    expect(result.error).toContain("Agent not found");
    expect(result.commands).toEqual([]);
  });
});

test("OpenCode emits reasoning events through daemon", { timeout: 60_000 }, async () => {
  const agent = await makeAgent({ model: "stand-in/thinks" });
  await ctx.client.observeTimeline([agent.id]).ready;
  const collector = createMessageCollector(ctx.client);
  expect(await ask(agent.id, "What is 2+2? Think step by step. Respond with exactly: 4")).toBe("4");

  const texts = (type: string) =>
    collector.messages.flatMap((message) => {
      if (message.type !== "agent_stream" || message.payload.event.type !== "timeline") return [];
      const { item } = message.payload.event;
      return item.type === type && "text" in item ? [item.text] : [];
    });
  await expect.poll(() => texts("assistant_message").join("")).toBe("4");
  expect(texts("reasoning").join("")).toBe("Two and two make four.");
  collector.unsubscribe();
  await ctx.client.deleteAgent(agent.id);
  expect(await ctx.client.fetchAgent(agent.id)).toBeNull();
});
