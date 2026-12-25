// After Paseo 0.22.4, packages/server/src/server/provider-switching.e2e.test.ts. What changed:
// - The real `claude` runs with a model that the test steers, and `codex` is the stand-in. Paseo's test puts providers
//   of its own into the daemon.
// - What Paseo's test reads inside the daemon is read here from what the providers got, or through the client.
// - What happens after a failed first turn, and after a restart of the daemon, is new.
import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { afterEach, describe, expect, test, vi } from "vitest";
import { CodexStandIn } from "../support/codex-stand-in.ts";
import { DaemonClient } from "../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";
import type { TestDaemonOptions } from "../support/daemon-program.ts";
import { OwnModel, send } from "../support/own-model.ts";
import { fetchTimelineItems, textsOf, userMessageIdForToken } from "../support/rewind-helpers.ts";
import { readSavedAgent, saveUnfinishedSwitch } from "../support/saved-state.ts";

/** Codex is asked this once while a conversation opens, and at no other time. */
const OPENING = "collaborationMode/list";
const WAIT = { timeout: 10_000, interval: 50 };
const GATED = "Long turn";
const LONG_ON_CODEX = "Then run the command `sleep 1`";

function answer(text: string) {
  const usage = { input_tokens: 10, output_tokens: 0 };
  const message = { id: `msg_${text}`, type: "message", role: "assistant", model: "claude-sonnet-4-6", content: [] };
  return [
    { type: "message_start", message: { ...message, stop_reason: null, stop_sequence: null, usage } },
    { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
    { type: "content_block_delta", index: 0, delta: { type: "text_delta", text } },
    { type: "content_block_stop", index: 0 },
    { type: "message_delta", delta: { stop_reason: "end_turn", stop_sequence: null }, usage: { output_tokens: 5 } },
    { type: "message_stop" },
  ];
}

describe("provider switching", { timeout: 60_000 }, () => {
  const cleanups: (() => Promise<void>)[] = [];

  afterEach(async () => {
    while (cleanups.length > 0) await cleanups.pop()!();
  });

  /** A Claude chat whose first turn finished, with Codex to switch to. */
  async function startClaudeChat(first = "First turn", folders: TestDaemonOptions = {}) {
    let finish = () => {};
    const mayFinish = new Promise<void>((resolve) => (finish = resolve));
    const model = await OwnModel.start("/v1/messages", async (response, index) => {
      const asked = JSON.parse(model.requests[index]) as { messages: { role: string; content: unknown }[] };
      const last = asked.messages.findLast(({ role }) => role === "user");
      if (JSON.stringify(last).includes(GATED)) await mayFinish;
      send(response, answer(`claude reply ${index + 1}`));
    });
    const options = { ...folders, claude: true, env: { ANTHROPIC_BASE_URL: model.url } };
    const context = await createDaemonTestContext(options);
    let stopped: Promise<void> | undefined;
    const stop = () => (stopped ??= context.cleanup());
    cleanups.push(async () => {
      finish();
      await stop();
      await model.stop();
    });
    const { client, daemon } = context;
    const codex = new CodexStandIn(daemon.userHome);
    const agent = await client.createAgent({
      provider: "claude",
      model: "claude-sonnet-4-6",
      cwd: daemon.workDir,
      title: "Chat",
    });
    await client.sendMessage(agent.id, first, { messageId: "msg-first" });
    await client.waitForFinish(agent.id, 15_000);

    return {
      context,
      options,
      stop,
      client,
      codex,
      finish,
      agentId: agent.id,
      cwd: daemon.workDir,
      /** What the model behind `claude` heard. */
      heard: () => model.requests.join("\n"),
      queuedIds: async () => (await client.listAgentQueue(agent.id)).items.map(({ id }) => id),
      provider: async () => (await client.fetchAgent(agent.id))!.agent.provider,
      switches: async () => {
        const items = await fetchTimelineItems(client, agent.id);
        return items.filter(({ type }) => type === "provider_switch");
      },
      /** Leaves Claude in a turn that goes on until `finish`. */
      startLongTurn: async () => {
        const before = model.requests.length;
        await client.sendMessage(agent.id, GATED, { messageId: "msg-long" });
        await vi.waitFor(() => expect(model.requests.length).toBeGreaterThan(before), WAIT);
      },
    };
  }

  async function connect({ daemon }: DaemonTestContext, more: object = {}): Promise<DaemonClient> {
    const client = new DaemonClient({ url: daemon.url, ...more });
    cleanups.push(() => client.close());
    await client.connect();
    return client;
  }

  test("a chat goes on with another provider, which hears what was said before", async () => {
    const { client, codex, context, agentId, provider } = await startClaudeChat("Remember the color blue");
    const legacy = await connect(context, {
      capabilities: {
        [CLIENT_CAPS.timelineProviderSwitches]: false,
        [CLIENT_CAPS.timelineRewindOperations]: true,
        [CLIENT_CAPS.selectiveAgentTimeline]: true,
      },
    });
    const target = { provider: "codex", modeId: "auto", text: "Continue on Codex", messageId: "msg-switch" };

    // After a target that did not open, the same message can be sent again.
    codex.failAlways("model/list", "Codex failed to open");
    await expect(client.switchAgentProvider(agentId, target)).rejects.toThrow("Codex failed to open");
    codex.stopFailing("model/list");
    expect(await provider()).toBe("claude");

    const switched = await client.switchAgentProvider(agentId, target);
    expect(switched.agent).toMatchObject({ id: agentId, provider: "codex", title: "Chat" });
    await client.waitForFinish(agentId, 15_000);
    const retried = await client.switchAgentProvider(agentId, target);
    expect(retried.agent?.provider).toBe("codex");

    expect(codex.prompts()).toHaveLength(1);
    const [history, prompt] = codex.prompts()[0].split("</chat-history-summary>");
    expect(history).toMatch(
      /^<chat-history-summary>\nChat history from this Paseo conversation before switching from claude to codex\.\nConversation: Chat\nDirectory: /,
    );
    expect(history).toContain("Remember the color blue");
    expect(history).toContain("claude reply 1");
    expect(prompt.trim()).toBe("Continue on Codex");

    const page = await client.fetchAgentTimeline(agentId, { direction: "tail", limit: 50 });
    const marker = page.entries.find(({ item }) => item.type === "provider_switch")!;
    expect(marker.item).toMatchObject({ fromProvider: "claude", toProvider: "codex", context: { includedItems: 2 } });
    expect(page.activeSegmentStartSeq).toBe(marker.seqStart);
    const older = await legacy.fetchAgentTimeline(agentId, { direction: "tail", limit: 50 });
    expect(older.entries.map(({ item }) => item.type)).not.toContain("provider_switch");
    expect(older.entries.filter(({ item }) => item.type === "user_message")).toHaveLength(2);

    await expect(client.switchAgentProvider(agentId, { ...target, messageId: "msg-again" })).rejects.toThrow(
      `Agent ${agentId} is already using provider 'codex'`,
    );
    const first = page.entries.find(({ item }) => item.type === "user_message")!.item;
    const firstId = first.type === "user_message" ? first.messageId! : "";
    await expect(client.rewindAgent(agentId, firstId, "conversation")).rejects.toThrow(
      "Cannot rewind to a message from a previous provider segment",
    );
  });

  test("a chat stays with its new provider if the first turn there does not start", async () => {
    const { client, codex, agentId, switches } = await startClaudeChat("Remember the color blue");
    codex.failOnce("turn/start", "Codex is busy");
    const target = { provider: "codex", modeId: "auto", text: "Continue on Codex", messageId: "msg-switch" };
    const error = await client.switchAgentProvider(agentId, target).then(
      () => null,
      (reason: Error & { agent?: { provider: string } }) => reason,
    );
    expect(error?.message).toContain("Codex is busy");
    expect(error?.agent?.provider).toBe("codex");

    // The provider still knows nothing, so the next message brings the history along.
    await client.sendMessage(agentId, "Are you there?", { messageId: "msg-next" });
    await client.waitForFinish(agentId, 15_000);
    expect(codex.prompts().at(-1)).toContain("Remember the color blue");
    expect(codex.prompts().at(-1)).toMatch(/<\/chat-history-summary>\s*Are you there\?$/);
    await client.sendMessage(agentId, "And now?", { messageId: "msg-last" });
    await client.waitForFinish(agentId, 15_000);
    expect(codex.prompts().at(-1)).toBe("And now?");
    expect(await switches()).toHaveLength(1);
  });

  test("another client cannot switch while a first turn runs on the target", async () => {
    const { client, codex, context, agentId, switches } = await startClaudeChat();
    const other = await connect(context);
    codex.hold(OPENING);
    const text = LONG_ON_CODEX;
    const first = client.switchAgentProvider(agentId, { provider: "codex", modeId: "auto", text, messageId: "msg-a" });
    await codex.arrived(OPENING);
    const second = other.switchAgentProvider(agentId, { provider: "claude", text: "No, here", messageId: "msg-b" });
    const refused = expect(second).rejects.toThrow(`Cannot switch provider while agent ${agentId} is running`);
    await delay(100);
    codex.release(OPENING);
    expect((await first).agent?.provider).toBe("codex");
    await refused;
    expect((await client.waitForFinish(agentId, 15_000)).status).toBe("idle");
    expect(await switches()).toHaveLength(1);
  });

  test("a rewind while the target opens is left out of the history", async () => {
    const { client, codex, context, agentId } = await startClaudeChat("Keep this requirement");
    await client.sendMessage(agentId, "Discard this requirement", { messageId: "msg-second" });
    await client.waitForFinish(agentId, 15_000);
    const other = await connect(context);
    const discarded = userMessageIdForToken(await fetchTimelineItems(client, agentId), "Discard");
    codex.hold(OPENING);
    const target = { provider: "codex", modeId: "auto", text: "Continue on Codex", messageId: "msg-switch" };
    const switched = client.switchAgentProvider(agentId, target);
    await codex.arrived(OPENING);
    try {
      await other.rewindAgent(agentId, discarded, "conversation");
    } finally {
      codex.release(OPENING);
    }
    expect((await switched).agent?.provider).toBe("codex");
    await vi.waitFor(() => expect(codex.prompts()).toHaveLength(1), WAIT);
    expect(codex.prompts()[0]).toContain("Keep this requirement");
    expect(codex.prompts()[0]).not.toContain("Discard this requirement");
  });

  test("settings for the old provider do not reach the new one", async () => {
    const { client, codex, context, agentId } = await startClaudeChat();
    const other = await connect(context);
    codex.hold(OPENING);
    const target = { provider: "codex", modeId: "auto", text: "Continue on Codex", messageId: "msg-switch" };
    const switched = client.switchAgentProvider(agentId, target);
    await codex.arrived(OPENING);
    await expect(other.setAgentModel(agentId, "claude-opus")).rejects.toThrow(
      `Cannot update settings while agent ${agentId} is switching providers without specifying expectedProvider`,
    );
    const late = other.setAgentModel(agentId, "claude-opus", { expectedProvider: "claude" });
    const refused = expect(late).rejects.toThrow(/provider 'claude'.*now using 'codex'/);
    await delay(100);
    codex.release(OPENING);
    expect((await switched).agent?.provider).toBe("codex");
    await refused;
    await client.setAgentModel(agentId, "gpt-5.4", { expectedProvider: "codex" });
    await other.setAgentModel(agentId, "gpt-5.4-mini");
    expect((await client.fetchAgent(agentId))!.agent.model).toBe("gpt-5.4-mini");
  });

  test("whoever waits for the agent hears the answer of the new provider", async () => {
    const { client, codex, context, agentId } = await startClaudeChat();
    const other = await connect(context);
    codex.hold(OPENING);
    const text = LONG_ON_CODEX;
    const target = { provider: "codex", modeId: "auto", text, messageId: "msg-switch" };
    const switched = client.switchAgentProvider(agentId, target);
    await codex.arrived(OPENING);
    const finished = other.waitForFinish(agentId, 15_000);
    expect(await Promise.race([finished, delay(100, "waits")])).toBe("waits");
    codex.release(OPENING);
    await switched;
    const { status, final, lastMessage } = await finished;
    expect({ status, provider: final?.provider, lastMessage }).toEqual({
      status: "idle",
      provider: "codex",
      lastMessage: "Hello world",
    });
  });

  test("an agent's message that comes while the target opens goes to the target", async () => {
    const { client, codex, agentId, cwd, heard, queuedIds } = await startClaudeChat();
    const sender = await client.createAgent({ provider: "claude", cwd, title: "Sender" });
    codex.hold(OPENING);
    const target = { provider: "codex", modeId: "auto", text: "Switch first", messageId: "msg-switch" };
    const switched = client.switchAgentProvider(agentId, target);
    await codex.arrived(OPENING);
    await client.sendMessage(agentId, "Report this", {
      messageId: "msg-report",
      sourceAgentId: sender.id,
      activeTurnBehavior: "queue",
    });
    // Longer than an agent's message waits for others.
    await delay(2500);
    expect(await queuedIds()).toEqual(["msg-report"]);
    codex.release(OPENING);
    await switched;
    await vi.waitFor(() => expect(codex.prompts()).toHaveLength(2), WAIT);
    expect(codex.prompts()[1]).toContain("Report this");
    expect(heard()).not.toContain("Report this");
  });

  test("a message that a stop held goes to the old provider first", async () => {
    const { client, codex, agentId, finish, heard, queuedIds, startLongTurn } = await startClaudeChat();
    await startLongTurn();
    await client.sendMessage(agentId, "Held before", { messageId: "msg-held", activeTurnBehavior: "queue" });
    await client.cancelAgent(agentId);
    await vi.waitFor(async () => expect(await client.listAgentQueue(agentId)).toMatchObject({ held: true }), WAIT);
    finish();

    const target = { provider: "codex", modeId: "auto", text: "Carry on here", messageId: "msg-switch" };
    const switched = await client.switchAgentProvider(agentId, target);
    expect(switched.deliveryStatus).toBe("queued");
    await vi.waitFor(() => expect(codex.prompts()).toHaveLength(1), WAIT);
    await vi.waitFor(async () => expect(await queuedIds()).toEqual([]), WAIT);
    expect(heard()).toContain("Held before");
    const [history, prompt] = codex.prompts()[0].split("</chat-history-summary>");
    expect(history).toContain("Held before");
    expect(prompt.trim()).toBe("Carry on here");
  });

  test("a switch in the queue waits for the end of the turn", async () => {
    const { client, codex, agentId, finish, heard, queuedIds, startLongTurn, switches } = await startClaudeChat();
    await startLongTurn();
    const target = { provider: "codex", modeId: "auto", text: "Do Z", messageId: "msg-z" };
    const queued = await client.switchAgentProvider(agentId, { ...target, activeTurnBehavior: "queue" });
    expect(queued).toMatchObject({ deliveryStatus: "queued", agent: { provider: "claude" } });
    const { items } = await client.listAgentQueue(agentId);
    expect(items).toMatchObject([
      { id: "msg-z", text: "Do Z", providerSwitch: { provider: "codex", modeId: "auto" } },
    ]);
    expect(codex.prompts()).toEqual([]);
    finish();
    await vi.waitFor(() => expect(codex.prompts()).toHaveLength(1), WAIT);
    expect(codex.prompts()[0]).toContain("Do Z");
    expect(heard()).not.toContain("Do Z");
    await vi.waitFor(async () => expect(await queuedIds()).toEqual([]), WAIT);
    expect(await switches()).toHaveLength(1);
  });

  test("a switch from the queue that has to go now ends the turn, and the others follow", async () => {
    const { client, codex, agentId, heard, queuedIds, startLongTurn } = await startClaudeChat();
    await startLongTurn();
    const queue = "queue" as const;
    const target = { provider: "codex", modeId: "auto", text: "Do Z now", messageId: "msg-now" };
    await client.switchAgentProvider(agentId, { ...target, activeTurnBehavior: queue });
    // Codex is the provider by then, so this one only changes the model.
    const again = { provider: "codex", model: "gpt-5.4-mini", text: "And this", messageId: "msg-again" };
    await client.switchAgentProvider(agentId, { ...again, activeTurnBehavior: queue });
    await client.sendMessage(agentId, "And that", { messageId: "msg-after", activeTurnBehavior: queue });
    await client.promoteAgentQueueItem(agentId, "msg-now", "interrupt");
    await vi.waitFor(() => expect(codex.prompts()).toHaveLength(3), WAIT);
    expect(codex.prompts()[0]).toMatch(/Do Z now$/);
    expect(codex.prompts().slice(1)).toEqual(["And this", "And that"]);
    expect(heard()).not.toContain("Do Z now");
    await vi.waitFor(async () => expect(await queuedIds()).toEqual([]), WAIT);
    expect((await client.fetchAgent(agentId))!.agent.model).toBe("gpt-5.4-mini");
  });

  test("a switch from the queue that fails stays there, and the chat stays where it is", async () => {
    const { client, codex, agentId, finish, provider, queuedIds, startLongTurn, switches } = await startClaudeChat();
    await startLongTurn();
    const target = { provider: "codex", modeId: "auto", text: "Do Z", messageId: "msg-z" };
    await client.switchAgentProvider(agentId, { ...target, activeTurnBehavior: "queue" });
    codex.failAlways("model/list", "Codex failed to open");
    finish();
    await vi.waitFor(async () => expect(await client.listAgentQueue(agentId)).toMatchObject({ held: true }), WAIT);
    expect(await queuedIds()).toEqual(["msg-z"]);
    expect(await switches()).toEqual([]);
    expect(await provider()).toBe("claude");
  });

  test("a switch from the queue whose first turn does not start shows the error and goes after the next message", async () => {
    const { client, codex, agentId, finish, queuedIds, startLongTurn, switches } = await startClaudeChat();
    await startLongTurn();
    const target = { provider: "codex", modeId: "auto", text: "Do Z", messageId: "msg-z" };
    await client.switchAgentProvider(agentId, { ...target, activeTurnBehavior: "queue" });
    codex.failOnce("turn/start", "Codex is busy");
    finish();
    await vi.waitFor(async () => expect(await client.listAgentQueue(agentId)).toMatchObject({ held: true }), WAIT);
    expect((await client.fetchAgent(agentId))!.agent).toMatchObject({
      provider: "codex",
      status: "error",
      attentionReason: "error",
    });
    expect(await queuedIds()).toEqual(["msg-z"]);
    await client.sendMessage(agentId, "Go on", { messageId: "msg-next" });
    await vi.waitFor(async () => expect(await queuedIds()).toEqual([]), WAIT);
    // The new message goes first, and brings the history along.
    await vi.waitFor(() => expect(codex.prompts()).toHaveLength(3), WAIT);
    expect(codex.prompts()[1]).toMatch(/<\/chat-history-summary>\s*Go on$/);
    expect(codex.prompts()[2]).toBe("Do Z");
    expect(await switches()).toHaveLength(1);
  });

  async function ownFolders(): Promise<TestDaemonOptions> {
    const root = await mkdtemp(path.join(os.tmpdir(), "provider-switching-"));
    cleanups.push(() => rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
    return { paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
  }

  async function startAgain(options: TestDaemonOptions): Promise<DaemonClient> {
    const { client, cleanup } = await createDaemonTestContext(options);
    cleanups.push(cleanup);
    return client;
  }

  test("a chat that moved goes on after a restart of the daemon", async () => {
    const chat = await startClaudeChat("Remember the color blue", await ownFolders());
    const { client, codex, agentId } = chat;
    const target = { provider: "codex", modeId: "auto", text: "Continue on Codex", messageId: "msg-switch" };
    await client.switchAgentProvider(agentId, target);
    await client.waitForFinish(agentId, 15_000);
    await chat.stop();
    const again = await startAgain(chat.options);
    await again.sendMessage(agentId, "Still there?", { messageId: "msg-later" });
    await again.waitForFinish(agentId, 15_000);
    expect(codex.prompts().at(-1)).toBe("Still there?");
    const texts = textsOf(await fetchTimelineItems(again, agentId), "user_message");
    expect(texts).toEqual(["Remember the color blue", "Continue on Codex", "Still there?"]);
  });

  test.each([
    { phase: "marker_committed", provider: "codex" },
    { phase: "preparing", provider: "claude" },
  ])("a daemon that died while a chat moved, with the move $phase, goes on with $provider", async (expected) => {
    const isOver = expected.phase === "marker_committed";
    const chat = await startClaudeChat("Remember the color blue", await ownFolders());
    const { client, agentId, context } = chat;
    const { paseoHome } = context.daemon;
    await vi.waitFor(() => expect(readSavedAgent(paseoHome, agentId)?.lastStatus).toBe("idle"), WAIT);
    const before = readSavedAgent(paseoHome, agentId)!;
    let target: { config?: object | null; persistence?: object | null } = { config: { modeId: "auto" } };
    let markerSeq = 0;
    if (isOver) {
      const words = { text: "Continue on Codex", messageId: "msg-switch" };
      await client.switchAgentProvider(agentId, { provider: "codex", modeId: "auto", ...words });
      await client.waitForFinish(agentId, 15_000);
      const page = await client.fetchAgentTimeline(agentId, { direction: "tail", limit: 50 });
      markerSeq = page.activeSegmentStartSeq!;
    }
    await chat.stop();
    if (isOver) target = readSavedAgent(paseoHome, agentId)!;
    saveUnfinishedSwitch(paseoHome, agentId, before, {
      id: "unfinished",
      messageId: "msg-switch",
      fromProvider: "claude",
      fromPersistence: before.persistence,
      fromModel: "claude-sonnet-4-6",
      toProvider: "codex",
      toConfig: target.config,
      targetPersistence: target.persistence ?? null,
      context: { includedItems: 2, truncated: false, charCount: 300, budgetChars: 100_000 },
      phase: expected.phase,
      ...(isOver && { markerSeq }),
    });

    const again = await startAgain(chat.options);
    await again.sendMessage(agentId, "Still there?", { messageId: "msg-later" });
    expect(await again.waitForFinish(agentId, 15_000)).toMatchObject({ status: "idle", final: { provider: expected.provider } });
    const markers = (await fetchTimelineItems(again, agentId)).filter(({ type }) => type === "provider_switch");
    expect(markers).toHaveLength(isOver ? 1 : 0);
  });
});
