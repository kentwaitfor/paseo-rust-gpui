// The first five tests are after Paseo 0.22.4,
// packages/server/src/server/agent/providers/codex-mcp-agent-commands.e2e.test.ts. Only the setup was changed.
// The others are not from Paseo.
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { owner } from "../../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  await ctx.cleanup();
}, 60_000);

const codexHome = () => path.join(ctx.daemon.userHome, ".codex");

function write(file: string, ...lines: string[]): void {
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, lines.join("\n"));
}

const writePrompt = (name: string, ...lines: string[]) =>
  write(path.join(codexHome(), "prompts", `${name}.md`), "---", ...lines);

const writeSkill = (folder: string, name: string, description: string) =>
  write(path.join(folder, name, "SKILL.md"), "---", `name: ${name}`, `description: ${description}`, "---", "", "Do it.");

const makeAgent = () =>
  ctx.client.createAgent({ provider: "codex", cwd: ctx.daemon.workDir, modeId: "full-access", title: "Commands" });

async function ask(agentId: string, text: string): Promise<string> {
  await ctx.client.sendMessage(agentId, text);
  const state = await ctx.client.waitForFinish(agentId, 30_000);
  expect(state.status).toBe("idle");
  return state.lastMessage ?? "";
}

async function timeline(agentId: string): Promise<Record<string, unknown>[]> {
  const { entries } = await ctx.client.fetchAgentTimeline(agentId, { limit: 0 });
  return entries.map(({ item }) => item as unknown as Record<string, unknown>);
}

/** What the conversation shows: who said what, and when it became shorter. */
async function shown(agentId: string): Promise<string[]> {
  const items = await timeline(agentId);
  return items.map(({ type, text, status, trigger }) =>
    type === "compaction" ? `${String(status)} ${String(trigger)}` : `${String(type)}: ${String(text)}`,
  );
}

const lastInput = () => ctx.daemon.codex.requests("turn/start").at(-1)?.params.input;

const textPart = (text: string) => ({ type: "text", text, text_elements: [] });

describe("codex agent commands E2E", () => {
  test("lists available slash commands for a codex agent", async () => {
    writePrompt("hello", "description: Test prompt", "argument-hint: NAME=<name>", "---", "", "Say hello to $NAME.");
    writeSkill(path.join(codexHome(), "skills"), "my-skill", "Test skill");
    ctx.daemon.codex.failAlways("skills/list", "no such method");
    const agent = await makeAgent();
    expect(agent.id).toBeTruthy();
    expect(agent.provider).toBe("codex");
    expect(agent.status).toBe("idle");

    const result = await ctx.client.listCommands({ agentId: agent.id });

    expect(result.error).toBeNull();
    expect(result.commands.length).toBeGreaterThan(0);
    for (const cmd of result.commands) {
      expect(cmd.name).toBeTruthy();
      expect(typeof cmd.description).toBe("string");
      expect(typeof cmd.argumentHint).toBe("string");
      expect(cmd.name.startsWith("/")).toBe(false);
    }
    const names = result.commands.map((c) => c.name);
    expect(names).toContain("my-skill");
    expect(names).toContain("prompts:hello");
  }, 30_000);

  test("executes a custom prompt via normal sendMessage path (prompts:*)", async () => {
    writePrompt("sayok", "description: Say OK", "argument-hint: NAME=<name>", "---", "", "Respond with exactly: PASEO_OK $NAME", "");
    const agent = await makeAgent();
    expect(await ask(agent.id, "/prompts:sayok NAME=world")).toContain("PASEO_OK world");
  }, 30_000);

  test("sendMessage routes known slash commands through standard run/stream", async () => {
    writePrompt("sayok", "description: Say OK", "---", "", "Respond with exactly: PASEO_OK", "");
    const agent = await makeAgent();
    expect(await ask(agent.id, "/prompts:sayok NAME=world")).toContain("PASEO_OK");
  }, 30_000);

  test("sendMessage keeps unknown slash input as plain prompt text", async () => {
    const agent = await makeAgent();
    const token = `RAW_PROMPT_TOKEN_${Date.now()}`;
    const said = await ask(agent.id, `/not-a-real-command respond with exactly: ${token}`);
    expect(said).toContain(token);
    expect(said).not.toContain("PASEO_SKILL_OK");
  }, 30_000);

  test("returns error for non-existent agent", async () => {
    const result = await ctx.client.listCommands({ agentId: "non-existent-agent-id" });
    expect(result.error).toBeTruthy();
    expect(result.error).toContain("Agent not found");
    expect(result.commands).toEqual([]);
  }, 30_000);
});

describe("what Codex offers", () => {
  test("an agent and a draft list the commands in the same order and form", async () => {
    writePrompt("b", "argument_hint: '<file>'", "---", "B");
    writePrompt("A", "description: First", "---", "A");
    ctx.daemon.codex.offerSkills([
      { name: "docs", path: "/top/docs", shortDescription: "Writes" },
      { name: "off", path: "/top/off", enabled: false },
      { name: "docs", path: "/top/other" },
      { name: "Zip", path: "/top/zip" },
    ]);
    const agent = await makeAgent();
    const ofAgent = await ctx.client.listCommands({ agentId: agent.id });
    const goal = {
      name: "goal",
      description: "Set, pause, resume, or clear the agent's goal",
      argumentHint: "[<objective>|pause|resume|clear]",
      kind: "command",
    };
    const compact = {
      name: "compact",
      description: "Summarize conversation to prevent hitting the context limit",
      argumentHint: "",
      kind: "command",
    };
    const docs = { name: "docs", description: "Writes", argumentHint: "", kind: "skill" };
    const prompts = [
      { name: "prompts:A", description: "First", argumentHint: "", kind: "command" },
      { name: "prompts:b", description: "Custom prompt", argumentHint: "<file>", kind: "command" },
    ];
    const zip = { name: "Zip", description: "Skill", argumentHint: "", kind: "skill" };
    expect(ofAgent.commands).toEqual([compact, docs, goal, ...prompts, zip]);

    const draftConfig = { provider: "codex" as const, cwd: ctx.daemon.workDir, model: "gpt-5.4" };
    const ofDraft = await ctx.client.listCommands("new", { draftConfig });
    expect(ofDraft.error).toBeNull();
    expect(ofDraft.commands).toEqual(ofAgent.commands);
  }, 30_000);

  test("a Codex from before the goals has no command for them", async () => {
    ctx.daemon.codex.pretendToBe("0.127.9");
    const agent = await makeAgent();
    const { commands } = await ctx.client.listCommands({ agentId: agent.id });
    expect(commands.map(({ name }) => name)).toEqual(["compact"]);
    await ask(agent.id, "/goal ship it");
    expect(lastInput()).toEqual([textPart("/goal ship it")]);
  }, 30_000);
});

describe("skills in a message", () => {
  test("a skill goes to Codex beside the text", async () => {
    ctx.daemon.codex.offerSkills([{ name: "docs", path: "/top/docs" }]);
    const agent = await makeAgent();
    await ask(agent.id, "Use /docs, not /docs/api.md");
    const skill = { type: "skill", name: "docs", path: "/top/docs" };
    expect(lastInput()).toEqual([skill, textPart("Use $docs, not /docs/api.md")]);

    writePrompt("with", "---", "First $1");
    await ask(agent.id, "/prompts:with /docs");
    expect(lastInput()).toEqual([skill, textPart("First $docs")]);
    const said = (await shown(agent.id)).filter((line) => line.startsWith("user_message"));
    expect(said).toEqual(["user_message: Use /docs, not /docs/api.md", "user_message: /prompts:with /docs"]);
  }, 30_000);

  test("a message with a skill replaces the turn that it could have joined", async () => {
    ctx.daemon.codex.offerSkills([{ name: "docs", path: "/top/docs" }]);
    const agent = await makeAgent();
    await ctx.client.sendMessage(agent.id, "HOLD_CHILD");
    await ctx.daemon.codex.arrived("turn/start");
    await ctx.client.sendAgentMessage(agent.id, "Use /docs", { activeTurnBehavior: "steer" });
    await ctx.daemon.codex.arrived("turn/start", 2);
    expect(ctx.daemon.codex.requests("turn/steer")).toEqual([]);
    expect((await ctx.client.waitForFinish(agent.id, 30_000)).status).toBe("idle");
  }, 30_000);
});

describe("commands beside the turns", () => {
  test("/compact makes the conversation shorter", async () => {
    const agent = await makeAgent();
    await ask(agent.id, "Say hello");
    await ctx.client.sendMessage(agent.id, "/compact");
    await expect.poll(() => shown(agent.id)).toEqual([
      "user_message: Say hello",
      "assistant_message: Hello world",
      "user_message: /compact",
      "loading manual",
      "completed manual",
    ]);
    expect(ctx.daemon.codex.requests("turn/start")).toHaveLength(1);

    ctx.daemon.codex.failOnce("thread/compact/start", "not now");
    await ctx.client.sendMessage(agent.id, "/compact");
    const failed = "assistant_message: Failed to compact context: not now\n\n";
    await expect.poll(async () => (await shown(agent.id)).at(-1)).toBe(failed);
  }, 30_000);

  test("/goal sets, stops and clears what Codex works towards", async () => {
    const agent = await makeAgent();
    const said = async (text: string, answer: string) => {
      await ctx.client.sendMessage(agent.id, text);
      await expect.poll(() => shown(agent.id)).toContain(`assistant_message: ${answer}\n\n`);
    };
    await said("/goal", "Usage: /goal <objective>|pause|resume|clear");
    await said("/goal ship it", "Goal set: ship it");
    await expect.poll(async () => (await shown(agent.id)).join("\n")).toContain("Worked on: ship it");
    await said("/goal PAUSE", "Goal paused.");
    await said("/goal resume", "Goal resumed.");
    await said("/goal clear", "Goal cleared.");
    ctx.daemon.codex.failOnce("thread/goal/clear", "no goal");
    await said("/goal clear", "Failed to update goal: no goal");

    const asked = ctx.daemon.codex.requests("thread/goal/set", "thread/goal/clear");
    const threadId = asked[0]?.params.threadId;
    expect(asked.map(({ params }) => params)).toEqual([
      { threadId, objective: "ship it", status: "active" },
      { threadId, status: "paused" },
      { threadId, status: "active" },
      { threadId },
      { threadId },
    ]);
    expect(ctx.daemon.codex.requests("turn/start")).toEqual([]);
  }, 30_000);

  test("the first message can be a command, and so can one from another agent", async () => {
    const agent = await ctx.client.createAgent({
      provider: "codex",
      cwd: ctx.daemon.workDir,
      modeId: "full-access",
      initialPrompt: "/goal ship it",
    });
    await expect.poll(() => shown(agent.id)).toContain("assistant_message: Goal set: ship it\n\n");
    const other = await makeAgent();
    const tools = await owner(ctx.daemon, other.id);
    await tools.use("send_agent_prompt", { agentId: agent.id, prompt: "/goal pause" });
    await expect.poll(() => shown(agent.id)).toContain("assistant_message: Goal paused.\n\n");
    // Codex was only asked for a name for the workspace.
    await expect.poll(() => ctx.daemon.codex.prompts().length).toBeGreaterThan(0);
    for (const prompt of ctx.daemon.codex.prompts()) expect(prompt).toContain("title");
  }, 30_000);

  test("a command does not stop the turn that runs", async () => {
    const agent = await makeAgent();
    await ctx.client.sendMessage(agent.id, "HOLD_CHILD");
    await ctx.daemon.codex.arrived("turn/start");
    await ctx.client.sendMessage(agent.id, "/goal pause");
    await expect.poll(() => shown(agent.id)).toContain("assistant_message: Goal paused.\n\n");
    expect(ctx.daemon.codex.requests("turn/interrupt", "turn/steer")).toEqual([]);
    await ctx.client.cancelAgent(agent.id);
  }, 30_000);
});
