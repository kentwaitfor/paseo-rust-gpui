// After Paseo 0.22.4, packages/server/src/server/agent/providers/opencode-v2.local.e2e.test.ts. What changed:
// - The model is a scripted one. It follows the words that Paseo's tests have for a live model, or calls the tool that
//   the prompt names.
// - A client talks to the daemon. Paseo's tests call the provider.
// - The real `opencode` runs. The tests are skipped if it is not installed.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import type { AgentTimelineItem } from "@getpaseo/protocol/agent-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";
import { LiveAgent } from "../../../support/live-agent.ts";
import { SCRIPTED_MODEL, ScriptedOpenCodeService, scriptedCall } from "../../../support/opencode-service.ts";

/** One red pixel. */
const PICTURE =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

const saidIn = (timeline: AgentTimelineItem[]) =>
  timeline.flatMap((item) => (item.type === "assistant_message" ? [item.text] : [])).join("");

describe.runIf(process.env.PARITY_OPENCODE)("OpenCode 2 through the daemon", () => {
  let root: string;
  let cwd: string;
  let service: ScriptedOpenCodeService;
  let context: DaemonTestContext | undefined;

  /** Each new home knows no agent, but OpenCode keeps its sessions. */
  const start = async (home = "home") => {
    await context?.cleanup();
    context = undefined;
    context = await createDaemonTestContext({
      realOpenCode: true,
      paseoHomeRoot: path.join(root, home),
      workDir: cwd,
      providerOverrides: { opencode: { env: service.ownedEnvironment } },
    });
    return context;
  };

  const newAgent = (more: Partial<Parameters<typeof LiveAgent.create>[1]> = {}) =>
    LiveAgent.create(context!.client, { provider: "opencode", cwd, model: SCRIPTED_MODEL, ...more });

  beforeEach(async () => {
    root = realpathSync(mkdtempSync(path.join(os.tmpdir(), "paseo-opencode-v2-")));
    cwd = path.join(root, "project");
    mkdirSync(cwd);
    service = await ScriptedOpenCodeService.start();
    await start();
  }, 60_000);

  afterEach(async () => {
    await context?.cleanup();
    context = undefined;
    await service.stop();
    rmSync(root, { recursive: true, force: true });
  }, 60_000);

  const edit = () => scriptedCall("edit", { path: path.join(cwd, "marker.txt"), oldString: "before", newString: "after" });
  const marker = () => readFileSync(path.join(cwd, "marker.txt"), "utf8");
  const firstMessage = async (agent: LiveAgent) => {
    const message = (await agent.timeline()).find((item) => item.type === "user_message");
    expect(message?.messageId).toBeTruthy();
    return message!.messageId!;
  };

  test("v2 shares a helper across agent identities and keeps the remaining session alive", async () => {
    const { daemon, client } = context!;
    const servers = () => daemon.openCodeStarts().filter((line) => line.startsWith("serve")).length;
    const first = await newAgent();
    // The port starts one more for the list of models.
    const before = servers();
    expect(before).toBeGreaterThan(0);
    const second = await newAgent();
    expect(servers()).toBe(before);
    const sessionOf = async (agent: LiveAgent) => (await agent.state()).runtimeInfo?.sessionId;
    const secondSession = await sessionOf(second);
    expect(await sessionOf(first)).not.toBe(secondSession);
    await client.archiveAgent(first.id);
    expect((await second.run("Reply with exactly ALIVE")).finalText).toBe("ALIVE");
    expect(await sessionOf(second)).toBe(secondSession);
  }, 60_000);

  test("v2 structured output survives history and does not affect the next ordinary turn", async () => {
    const agent = await newAgent({
      initialPrompt: scriptedCall("paseo_structured_output", { value: { answer: 42 } }),
      outputSchema: {
        type: "object",
        properties: { answer: { type: "integer", const: 42 } },
        required: ["answer"],
        additionalProperties: false,
      },
    });
    const result = await agent.finish(0);
    expect(JSON.parse(result.finalText)).toEqual({ answer: 42 });
    await context!.client.refreshAgent(agent.id);
    expect(await agent.timeline()).toEqual(
      expect.arrayContaining([expect.objectContaining({ type: "assistant_message", text: result.finalText })]),
    );
    const ordinary = await agent.run("Reply with exactly ORDINARY, without using tools.");
    expect(ordinary.finalText.trim()).toBe("ORDINARY");
  }, 120_000);

  test("v2 preserves final text without duplicating streamed content", async () => {
    const agent = await newAgent();
    const chunks: string[] = [];
    context!.client.subscribeAgentTimeline(agent.id, (message) => {
      if (message.type !== "agent_stream") return;
      const { event } = message.payload;
      if (event.type === "timeline" && event.item.type === "assistant_message") chunks.push(event.item.text);
    });
    const result = await agent.run("Count from one to five, one word per line, with no tools.");
    expect(chunks.length).toBeGreaterThanOrEqual(1);
    await context!.client.refreshAgent(agent.id);
    const persisted = saidIn(await agent.timeline());
    expect(chunks.join("")).toBe(persisted);
    expect(result.finalText).toBe(persisted);
    expect(persisted).toBe("one\ntwo\nthree\nfour\nfive");
  }, 120_000);

  test("v2 handles live tool approvals and questions", async () => {
    const agent = await newAgent({ providerOptions: { permission: { bash: "ask" } } });
    const { client } = context!;
    await client.sendMessage(agent.id, scriptedCall("shell", { command: "printf PASEO_APPROVED", description: "Print" }));
    await expect.poll(async () => (await agent.pending()).length, { timeout: 30_000 }).toBe(1);
    await agent.answer({ behavior: "allow", selectedActionId: "once" });
    const command = await agent.finish(0);
    expect(command.finalText).toContain("PASEO_APPROVED");
    expect(agent.asked.map(({ kind }) => kind)).toContain("tool");

    const before = (await agent.timeline()).length;
    const options = ["Red", "Blue"].map((label) => ({ label, description: `The color ${label}` }));
    const questions = [{ header: "Color", question: "Which color?", options }];
    await client.sendMessage(agent.id, scriptedCall("question", { questions }));
    await expect.poll(async () => (await agent.pending()).length, { timeout: 30_000 }).toBe(1);
    await agent.answer({ behavior: "allow", updatedInput: { answers: { Color: "Blue" } } });
    expect((await agent.finish(before)).finalText).toContain("Blue");
    expect(agent.asked.map(({ kind }) => kind)).toContain("question");
    expect(await agent.pending()).toEqual([]);
  }, 120_000);

  test("v2 stops a running tool before replacement work and imports the same session", async () => {
    const agent = await newAgent({ featureValues: { auto_accept: true } });
    let canceled = 0;
    context!.client.subscribeAgentTimeline(agent.id, (message) => {
      if (message.type === "agent_stream" && message.payload.event.type === "turn_canceled") canceled += 1;
    });
    await context!.client.sendMessage(agent.id, scriptedCall("shell", { command: "sleep 30", description: "Wait" }));
    const isRunning = async () =>
      (await agent.timeline()).some((item) => item.type === "tool_call" && item.status === "running");
    await expect.poll(isRunning, { timeout: 45_000 }).toBe(true);
    const stopping = context!.client.cancelAgent(agent.id);
    const before = (await agent.timeline()).length;
    await context!.client.sendMessage(agent.id, "Reply with exactly REPLACED. Do not use tools.");
    await stopping;
    expect((await agent.finish(before)).finalText.trim()).toBe("REPLACED");
    expect(canceled).toBe(1);
    const handle = (await agent.state()).persistence!.nativeHandle!;

    const { client } = await start("other-home");
    const listing = await client.fetchRecentProviderSessions({ cwd, providers: ["opencode"] });
    expect(listing.entries.map((entry) => entry.providerHandleId)).toContain(handle);
    const imported = await client.importAgent({ providerId: "opencode", providerHandleId: handle, cwd });
    expect(imported.persistence?.nativeHandle).toBe(handle);
    expect(await LiveAgent.of(client, imported.id).timeline()).toEqual(
      expect.arrayContaining([expect.objectContaining({ type: "assistant_message", text: "REPLACED" })]),
    );
  }, 120_000);

  test("v2 rewinds conversation and files and reports autonomous subagents", async () => {
    writeFileSync(path.join(cwd, "marker.txt"), "before\n");
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false", ...args], { cwd });
    git("init", "-q");
    git("add", "marker.txt");
    git("commit", "-qm", "baseline");
    const agent = await newAgent({ featureValues: { auto_accept: true } });
    const { client } = context!;
    await client.setAgentMode(agent.id, "plan");
    expect((await agent.state()).currentModeId).toBe("plan");
    await client.setAgentMode(agent.id, "build");
    await agent.run(edit());
    expect(marker().trim()).toBe("after");
    await client.rewindAgent(agent.id, await firstMessage(agent), "both");
    expect(marker()).toBe("before\n");
    expect(saidIn(await agent.timeline())).toBe("");
    await agent.run(
      scriptedCall("subagent", { agent: "general", description: "Say so", prompt: "Reply with exactly CHILD_OK without using tools." }),
    );
    // OpenCode lets it work in the background, and tells the agent when it is done.
    await expect.poll(async () => saidIn(await agent.timeline()), { timeout: 30_000 }).toContain("CHILD_OK");
    const states = async () =>
      (await client.listProviderSubagents(agent.id)).subagents.map(({ status }) => status);
    await expect.poll(states, { timeout: 10_000 }).toContain("completed");
    expect(await agent.helpersSaid()).toContain("CHILD_OK");
  }, 180_000);

  test("v2 rewinds the conversation only and keeps file edits on disk", async () => {
    writeFileSync(path.join(cwd, "marker.txt"), "before\n");
    const agent = await newAgent({ featureValues: { auto_accept: true } });
    await context!.client.setAgentMode(agent.id, "build");
    await agent.run(edit());
    expect(marker().trim()).toBe("after");
    await context!.client.rewindAgent(agent.id, await firstMessage(agent), "conversation");
    expect(marker().trim()).toBe("after");
    expect(saidIn(await agent.timeline())).toBe("");
  }, 180_000);

  test("v2 executes commands and retains context after compaction", async () => {
    const commands = path.join(cwd, ".opencode", "command");
    mkdirSync(commands, { recursive: true });
    writeFileSync(
      path.join(commands, "validation.md"),
      "---\ndescription: Validation command\n---\nReply with exactly COMMAND_OK. Do not use tools.\n",
    );
    const agent = await newAgent();
    const { client } = context!;
    await client.setAgentThinkingOption(agent.id, "low");
    expect((await agent.state()).runtimeInfo?.thinkingOptionId).toBe("low");
    expect((await client.listCommands(agent.id)).commands).toEqual(
      expect.arrayContaining([expect.objectContaining({ name: "validation", kind: "command" })]),
    );
    expect((await agent.run("/validation")).finalText).toContain("COMMAND_OK");
    await agent.run("Remember the secret word ORANGE. Reply OK without tools.");
    await agent.run("/compact");
    expect(
      (await agent.run("What secret word did I ask you to remember? Reply with only that word.")).finalText,
    ).toContain("ORANGE");
  }, 180_000);

  test("v2 executes discovered skills and accepts image attachments", async () => {
    const skill = path.join(cwd, ".opencode", "skills", "validation");
    mkdirSync(skill, { recursive: true });
    writeFileSync(
      path.join(skill, "SKILL.md"),
      "---\nname: validation\ndescription: Validation skill\n---\nReply with exactly SKILL_OK when asked to use this skill. Do not use tools.\n",
    );
    const agent = await newAgent();
    const { commands } = await context!.client.listCommands(agent.id);
    const found = commands.find(({ kind, name }) => kind === "skill" && name.includes("validation"));
    expect(found).toBeDefined();
    expect((await agent.run(`/${found!.name}`)).finalText).toContain("SKILL_OK");
    const result = await agent.run(
      "An image is attached. Reply exactly IMAGE_OK if you received it. Do not use tools.",
      { images: [{ data: PICTURE, mimeType: "image/png" }] },
    );
    expect(result.finalText).toContain("IMAGE_OK");
  }, 120_000);
});
