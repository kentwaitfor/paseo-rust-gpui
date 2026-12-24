// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/daemon-restart-resume.e2e.test.ts. The setup was changed:
// - The stand-in for Codex takes the place of Paseo's fake provider, because it can hold a turn and a resume.
// - Paseo's fixture does not say where the daemon's private socket is, so there 5 of these tests fail with
//   "Unauthorized". Here they get it from the daemon's own file.
// - The marker is checked in the agent's answer, because the real Codex provider does not save it.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import type { AgentPersistenceHandle } from "@getpaseo/protocol/agent-types";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { ownerRequest, readOwnerEndpointFromHome } from "../../support/owner-request.ts";
import {
  readSavedAgent,
  readSavedQueue,
  readSavedSubscriptions,
  saveDispatchingMessage,
} from "../../support/saved-state.ts";

function tmpCwd(): string {
  return mkdtempSync(path.join(tmpdir(), "daemon-restart-resume-"));
}

describe("daemon restart resume", () => {
  let ctx: DaemonTestContext;
  let paseoHomeRoot: string;

  beforeEach(async () => {
    paseoHomeRoot = mkdtempSync(path.join(tmpdir(), "daemon-restart-home-"));
    ctx = await createDaemonTestContext({ paseoHomeRoot });
  });

  afterEach(async () => {
    await ctx.cleanup();
    rmSync(paseoHomeRoot, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }, 60_000);

  test("Codex agent survives daemon restart with persistence handle", async () => {
    const cwd = tmpCwd();
    const marker = `DAEMON_RESTART_MARKER_${Date.now()}`;
    try {
      const agent = await ctx.client.createAgent({
        provider: "codex",
        cwd,
        title: "Daemon Restart Test Agent",
        modeId: "full-access",
      });

      await ctx.client.sendMessage(
        agent.id,
        `Remember this marker string for a test: "${marker}".`,
      );

      const afterRemember = await ctx.client.waitForFinish(agent.id, 5_000);
      expect(afterRemember.status).toBe("idle");
      expect(afterRemember.final?.persistence).toBeTruthy();

      const handle = afterRemember.final!.persistence as AgentPersistenceHandle;

      await ctx.cleanup();
      // Codex keeps its conversations in the user's home folder, so the next daemon gets the same one.
      ctx = await createDaemonTestContext({ paseoHomeRoot });

      const resumed = await ctx.client.resumeAgent(handle);
      await ctx.client.sendMessage(
        resumed.id,
        "What was the marker string I asked you to remember earlier?",
      );

      const afterRecall = await ctx.client.waitForFinish(resumed.id, 5_000);
      expect(afterRecall.status).toBe("idle");
      expect(afterRecall.final?.persistence).toBeTruthy();
      const { entries } = await ctx.client.fetchAgentTimeline(resumed.id, {});
      const said = entries.map(({ item }) => (item.type === "assistant_message" ? item.text : ""));
      expect(said.join("")).toContain(marker);

      await ctx.client.deleteAgent(resumed.id);
    } finally {
      rmSync(cwd, { recursive: true, force: true });
    }
  }, 30_000);
});

interface Fixture {
  child: TestDaemon;
  port: number;
  paseoHome: string;
  cwd: string;
  ownerEndpoint: string;
}

const stopped = new Set<TestDaemon>();

async function restartFixture(
  root: string,
  settings: { resumeOnStartup?: boolean; resumePrompt?: string } = {},
  fixture: { holdResume?: boolean } = {},
): Promise<Fixture> {
  if (fixture.holdResume) await writeFile(holdResumeFile(root), "");
  const child = await TestDaemon.start({
    paseoHomeRoot: root,
    workDir: path.join(root, "static"),
    agentSettings: settings,
  });
  return {
    child,
    port: child.port,
    paseoHome: child.paseoHome,
    cwd: child.workDir,
    ownerEndpoint: await readOwnerEndpointFromHome(child.paseoHome),
  };
}
async function stopFixture(child: TestDaemon, abrupt: boolean) {
  if (stopped.has(child)) return;
  stopped.add(child);
  await (abrupt ? child.kill() : child.close());
}
function holdResumeFile(root: string): string {
  return path.join(root, ".codex", "stand-in-hold-resume");
}
interface StartedTurn {
  prompt: string;
  /** Everything that the provider got, with its images. */
  input: unknown;
  config: Record<string, unknown>;
}
/** The turns that the daemons started, from what the stand-in for Codex was asked. */
async function readTurns(root: string): Promise<StartedTurn[]> {
  let log: string;
  try {
    log = await readFile(path.join(root, ".codex", "stand-in.jsonl"), "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  }
  return log
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line) as { method?: string; params: Record<string, unknown> })
    .filter(({ method }) => method === "turn/start")
    .map(({ params: { input, threadId: _, ...config } }) => ({
      prompt: (input as { text?: string }[]).map(({ text }) => text ?? "").join(""),
      input,
      config,
    }));
}
/** The prompts that tell an agent about another one. */
async function readPrompts(root: string): Promise<string[]> {
  const prompts = (await readTurns(root)).map(({ prompt }) => prompt);
  return prompts.filter((prompt) => prompt.includes('kind="agent-notification"'));
}

test.each([false, true])(
  "durable finish subscriptions recover a running child after restart (abrupt=%s)",
  async (abrupt) => {
    const root = await mkdtemp(path.join(tmpdir(), "durable-finish-process-"));
    const processes: TestDaemon[] = [];
    let client: DaemonClient | undefined;
    let mcp: Client | undefined;
    try {
      const first = await restartFixture(root, { resumeOnStartup: true });
      processes.push(first.child);
      client = new DaemonClient({ url: `ws://127.0.0.1:${first.port}/ws`, appVersion: "0.13.0" });
      await client.connect();
      await client.fetchAgents({ subscribe: {} });
      const parent = await client.createAgent({
        provider: "codex",
        cwd: first.cwd,
        title: "Durable parent",
        modeId: "full-access",
      });
      mcp = new Client({ name: "durable-parent", version: "1" });
      await mcp.connect(
        new StreamableHTTPClientTransport(
          new URL(`http://127.0.0.1:${first.port}/_internal/mcp/agents?callerAgentId=${parent.id}`),
          {
            requestInit: ownerRequest(first.ownerEndpoint),
          },
        ),
      );
      const result = await mcp.callTool({
        name: "create_agent",
        arguments: {
          provider: "codex/gpt-5.4-mini",
          title: "Held child",
          initialPrompt: "HOLD_CHILD",
        },
      });
      expect(result.isError).not.toBe(true);
      const childId = (result.structuredContent as { agentId: string }).agentId;
      expect((await client.fetchAgent(childId))?.agent.status).toBe("running");
      // Kill only after the running snapshot commits, so this exercises bootstrap repair
      // rather than recovery of the earlier idle snapshot while its write is pending.
      await expect
        .poll(
          async () =>
            readSavedAgent(first.paseoHome, childId)?.lastStatus,
        )
        .toBe("running");
      expect(await readSavedSubscriptions(first.paseoHome)).toHaveLength(1);
      await mcp.close();
      mcp = undefined;
      await client.close();
      client = undefined;
      await stopFixture(first.child, abrupt);
      const second = await restartFixture(root, { resumeOnStartup: true });
      processes.push(second.child);
      await expect.poll(() => readPrompts(root), { timeout: 15000 }).toHaveLength(1);
      const prompts = await readPrompts(root);
      expect(prompts[0]).toContain(`Agent ${childId}`);
      expect(prompts[0]).not.toContain("was closed");
      const recoveredPrompts = await readTurns(root);
      expect(recoveredPrompts.filter((entry) => entry.prompt === "Resume working.")).toHaveLength(
        1,
      );
      const restored = recoveredPrompts.find((entry) => entry.prompt === "Resume working.")!.config;
      const original = recoveredPrompts.find((entry) =>
        String(entry.prompt).includes("HOLD_CHILD"),
      )!.config;
      expect(restored).toMatchObject({
        model: original.model,
        approvalPolicy: original.approvalPolicy,
        sandboxPolicy: original.sandboxPolicy,
        cwd: original.cwd,
      });

      // Subscription remains durable in SQLite with lastNotifiedTurnId recorded.
      await expect
        .poll(async () => (await readSavedSubscriptions(second.paseoHome))[0]?.lastNotifiedTurnId, {
          timeout: 5000,
        })
        .toBeTruthy();
      client = new DaemonClient({ url: `ws://127.0.0.1:${second.port}/ws`, appVersion: "0.13.0" });
      await client.connect();
      await client.fetchAgents({ subscribe: {} });
      expect((await client.fetchAgent(childId))?.agent.status).toBe("idle");
      await client.close();
      client = undefined;
      await stopFixture(second.child, false);
      const third = await restartFixture(root, { resumeOnStartup: true });
      processes.push(third.child);
      // Third restart must not replay the already-notified turn.
      expect(await readPrompts(root)).toHaveLength(1);
      expect(await readSavedSubscriptions(third.paseoHome)).toHaveLength(1);
    } finally {
      await mcp?.close();
      await client?.close();
      for (const child of processes.toReversed()) await stopFixture(child, true);
      await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  },
  60000,
);

test.each([undefined, false, true])(
  "host restart recovery settings (enabled=%s)",
  async (enabled) => {
    const root = await mkdtemp(path.join(tmpdir(), "resume-settings-process-"));
    const processes: TestDaemon[] = [];
    let client: DaemonClient | undefined;
    const settings = { resumeOnStartup: enabled, resumePrompt: "Continue exactly.\n" };
    try {
      const first = await restartFixture(root, settings);
      processes.push(first.child);
      client = new DaemonClient({ url: `ws://127.0.0.1:${first.port}/ws`, appVersion: "0.13.0" });
      await client.connect();
      const working = await client.createAgent({
        provider: "codex",
        cwd: first.cwd,
        modeId: "full-access",
      });
      const idle = await client.createAgent({
        provider: "codex",
        cwd: first.cwd,
        modeId: "full-access",
      });
      await client.sendMessage(working.id, "HOLD_CHILD");
      await expect
        .poll(
          async () =>
            readSavedAgent(first.paseoHome, working.id)?.lastStatus,
        )
        .toBe("running");
      // Codex names its conversation a moment after the turn begins.
      await expect
        .poll(() => readSavedAgent(first.paseoHome, working.id)?.persistence?.sessionId)
        .toBeTruthy();
      const original = readSavedAgent(first.paseoHome, working.id);
      await client.close();
      client = undefined;
      await stopFixture(first.child, false);
      const second = await restartFixture(root, settings);
      processes.push(second.child);
      client = new DaemonClient({ url: `ws://127.0.0.1:${second.port}/ws`, appVersion: "0.13.0" });
      await client.connect();
      // Resume runs in the background; it is done once the saved intent is consumed.
      await expect
        .poll(
          async () =>
            readSavedAgent(second.paseoHome, working.id)?.resumeOnStartup,
          { timeout: 10000 },
        )
        .toBe(false);
      const resumePrompts = async () =>
        (await readTurns(root)).filter((entry) => entry.prompt === settings.resumePrompt);
      await expect.poll(resumePrompts).toHaveLength(enabled ? 1 : 0);
      expect((await client.fetchAgent(idle.id))?.agent.status).toBe("closed");
      const restored = readSavedAgent(second.paseoHome, working.id);
      expect(restored?.persistence?.sessionId).toBe(original?.persistence?.sessionId);
    } finally {
      await client?.close();
      for (const child of processes.toReversed()) await stopFixture(child, true);
      await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  },
  60000,
);

test("a provider that is slow to reopen does not hold daemon startup", async () => {
  const root = await mkdtemp(path.join(tmpdir(), "resume-background-process-"));
  const processes: TestDaemon[] = [];
  let client: DaemonClient | undefined;
  try {
    const first = await restartFixture(root, { resumeOnStartup: true });
    processes.push(first.child);
    client = new DaemonClient({ url: `ws://127.0.0.1:${first.port}/ws`, appVersion: "0.13.0" });
    await client.connect();
    const working = await client.createAgent({
      provider: "codex",
      cwd: first.cwd,
      modeId: "full-access",
    });
    await client.sendMessage(working.id, "HOLD_CHILD");
    await expect
      .poll(
        async () =>
          readSavedAgent(first.paseoHome, working.id)?.lastStatus,
      )
      .toBe("running");
    await client.close();
    client = undefined;
    await stopFixture(first.child, false);

    const second = await restartFixture(root, { resumeOnStartup: true }, { holdResume: true });
    processes.push(second.child);
    client = new DaemonClient({ url: `ws://127.0.0.1:${second.port}/ws`, appVersion: "0.13.0" });
    await client.connect();
    expect((await client.fetchAgent(working.id))?.agent.id).toBe(working.id);
    await rm(holdResumeFile(root));
    await expect
      .poll(async () =>
        (await readTurns(root)).filter(({ prompt }) => prompt === "Resume working."),
      )
      .toHaveLength(1);
  } finally {
    await client?.close();
    for (const child of processes.toReversed()) await stopFixture(child, true);
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}, 30000);

/** Real daemon processes: state reaches disk asynchronously. */
const SETTLE = { timeout: 15000 };
async function connectClient(port: number): Promise<DaemonClient> {
  const client = new DaemonClient({ url: `ws://127.0.0.1:${port}/ws`, appVersion: "0.13.0" });
  await client.connect();
  await client.fetchAgents({ subscribe: {} });
  return client;
}
/** Codex gets the path of a picture. This puts the picture itself in its place. */
function withPictures(key: string, value: unknown): unknown {
  return key === "path" ? readFileSync(value as string).toString("base64") : value;
}
async function readAllPrompts(root: string): Promise<string[]> {
  return (await readTurns(root)).map(({ input }) => JSON.stringify(input, withPictures));
}
async function promptsContaining(root: string, text: string): Promise<string[]> {
  return (await readAllPrompts(root)).filter((prompt) => prompt.includes(text));
}
/** An agent whose turn stays open until the daemon process goes away. */
async function createBusyAgent(client: DaemonClient, paseoHome: string, cwd: string) {
  const agent = await client.createAgent({ provider: "codex", cwd, modeId: "full-access" });
  await client.sendMessage(agent.id, "HOLD_CHILD");
  await expect
    .poll(
      async () =>
        readSavedAgent(paseoHome, agent.id)?.lastStatus,
      SETTLE,
    )
    .toBe("running");
  return agent.id;
}
async function withDaemons(
  run: (daemons: {
    root: string;
    start(): ReturnType<typeof restartFixture>;
    connect(port: number): Promise<DaemonClient>;
  }) => Promise<void>,
): Promise<void> {
  const root = await mkdtemp(path.join(tmpdir(), "durable-queue-process-"));
  const processes: TestDaemon[] = [];
  const clients: DaemonClient[] = [];
  try {
    await run({
      root,
      async start() {
        const fixture = await restartFixture(root);
        processes.push(fixture.child);
        return fixture;
      },
      async connect(port) {
        const client = await connectClient(port);
        clients.push(client);
        return client;
      },
    });
  } finally {
    for (const client of clients) await client.close();
    for (const child of processes.toReversed()) await stopFixture(child, true);
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

test.each([false, true])(
  "a queued agent message survives a restart and runs before its finish notice (abrupt=%s)",
  async (abrupt) => {
    await withDaemons(async ({ root, start, connect }) => {
      const first = await start();
      const client = await connect(first.port);
      const parent = await client.createAgent({
        provider: "codex",
        cwd: first.cwd,
        modeId: "full-access",
      });
      const childId = await createBusyAgent(client, first.paseoHome, first.cwd);
      const mcp = new Client({ name: "queue-parent", version: "1" });
      await mcp.connect(
        new StreamableHTTPClientTransport(
          new URL(`http://127.0.0.1:${first.port}/_internal/mcp/agents?callerAgentId=${parent.id}`),
          {
            requestInit: ownerRequest(first.ownerEndpoint),
          },
        ),
      );
      await mcp.callTool({
        name: "subscribe_agent",
        arguments: { agentId: childId },
      });
      const sent = await mcp.callTool({
        name: "send_agent_prompt",
        arguments: { agentId: childId, prompt: "QUEUED_FOLLOW_UP" },
      });
      expect(sent.structuredContent).toMatchObject({ deliveryStatus: "queued", subscribed: true });
      expect(await readSavedQueue(first.paseoHome, childId)).toMatchObject([
        { text: "QUEUED_FOLLOW_UP", held: false },
      ]);
      await mcp.close();
      await client.close();
      await stopFixture(first.child, abrupt);

      await start();
      await expect.poll(() => readPrompts(root), SETTLE).toHaveLength(1);

      const prompts = await readAllPrompts(root);
      const followUp = prompts.findIndex(
        (prompt) => prompt.includes("QUEUED_FOLLOW_UP") && !prompt.includes("agent-notification"),
      );
      const notice = prompts.findIndex((prompt) => prompt.includes("agent-notification"));
      expect(followUp).toBeGreaterThanOrEqual(0);
      expect(notice).toBeGreaterThan(followUp);
      expect(prompts[notice]).toContain("finished.");
      expect(prompts[notice]).not.toContain("was closed");
    });
  },
  60000,
);

test("Stop holds the queue and its finish notice across a restart until the next prompt", async () => {
  await withDaemons(async ({ root, start, connect }) => {
    const first = await start();
    const client = await connect(first.port);
    const parent = await client.createAgent({
      provider: "codex",
      cwd: first.cwd,
      modeId: "full-access",
    });
    const agentId = await createBusyAgent(client, first.paseoHome, first.cwd);
    const mcp = new Client({ name: "held-parent", version: "1" });
    await mcp.connect(
      new StreamableHTTPClientTransport(
        new URL(`http://127.0.0.1:${first.port}/_internal/mcp/agents?callerAgentId=${parent.id}`),
        {
          requestInit: ownerRequest(first.ownerEndpoint),
        },
      ),
    );
    await mcp.callTool({
      name: "send_agent_prompt",
      arguments: { agentId, prompt: "HELD_NOTE respond with exactly: HELD_DONE" },
    });
    await client.cancelAgent(agentId);
    await expect
      .poll(() => readSavedQueue(first.paseoHome, agentId), SETTLE)
      .toMatchObject([{ text: "HELD_NOTE respond with exactly: HELD_DONE", held: true }]);
    await mcp.callTool({
      name: "subscribe_agent",
      arguments: { agentId },
    });
    await mcp.close();
    await client.close();
    await stopFixture(first.child, false);

    const second = await start();
    const restarted = await connect(second.port);
    expect(await readSavedQueue(second.paseoHome, agentId)).toMatchObject([{ held: true }]);
    await restarted.sendMessage(agentId, "NEXT_PROMPT respond with exactly: FOLLOW_UP_DONE");

    // The held message stays held across restart, drains after the next prompt reopens the queue,
    // and the durable subscription notifies once settled.
    await expect.poll(() => readSavedQueue(second.paseoHome, agentId), SETTLE).toEqual([]);
    await expect
      .poll(async () => (await readPrompts(root)).join("\n"), SETTLE)
      .toContain("HELD_DONE");
    const prompts = await readAllPrompts(root);
    const nextIdx = prompts.findIndex((prompt) => prompt.includes("NEXT_PROMPT"));
    const heldIdx = prompts.findIndex((prompt) => prompt.includes("HELD_NOTE"));
    expect(nextIdx).toBeGreaterThanOrEqual(0);
    expect(heldIdx).toBeGreaterThan(nextIdx);
  });
}, 60000);

test("archive and delete drop a recipient's queue, and shutdown keeps it", async () => {
  await withDaemons(async ({ root, start, connect }) => {
    const first = await start();
    const client = await connect(first.port);
    const archived = await createBusyAgent(client, first.paseoHome, first.cwd);
    const deleted = await createBusyAgent(client, first.paseoHome, first.cwd);
    const kept = await createBusyAgent(client, first.paseoHome, first.cwd);
    for (const agentId of [archived, deleted, kept])
      await client.sendMessage(agentId, `NOTE_FOR_${agentId}`, { activeTurnBehavior: "queue" });

    await client.archiveAgent(archived);
    await client.deleteAgent(deleted);

    await expect.poll(() => readSavedQueue(first.paseoHome, archived), SETTLE).toEqual([]);
    await expect.poll(() => readSavedQueue(first.paseoHome, deleted), SETTLE).toEqual([]);
    await client.close();
    await stopFixture(first.child, false);
    expect(await readSavedQueue(first.paseoHome, kept)).toMatchObject([
      { text: `NOTE_FOR_${kept}`, held: false },
    ]);
    expect(await promptsContaining(root, `NOTE_FOR_${archived}`)).toEqual([]);
    expect(await promptsContaining(root, `NOTE_FOR_${deleted}`)).toEqual([]);
    expect(await promptsContaining(root, `NOTE_FOR_${kept}`)).toEqual([]);
  });
}, 60000);

test("a retried queued message is delivered once across a restart, with its image in uploads", async () => {
  await withDaemons(async ({ root, start, connect }) => {
    const first = await start();
    const client = await connect(first.port);
    const agentId = await createBusyAgent(client, first.paseoHome, first.cwd);
    const imageData = Buffer.from("queued image bytes").toString("base64");
    const options = {
      messageId: "retried-message",
      activeTurnBehavior: "queue" as const,
      images: [{ data: imageData, mimeType: "image/png" }],
    };
    await client.sendMessage(agentId, "RETRIED_NOTE", options);
    await client.sendMessage(agentId, "RETRIED_NOTE", options);

    const saved = await readSavedQueue(first.paseoHome, agentId);
    expect(saved).toMatchObject([
      { text: "RETRIED_NOTE", attachments: [{ type: "uploaded_file", role: "image" }] },
    ]);
    expect(JSON.stringify(saved)).not.toContain(imageData);
    await client.close();
    await stopFixture(first.child, true);

    const second = await start();
    await expect.poll(() => promptsContaining(root, "RETRIED_NOTE"), SETTLE).toHaveLength(1);
    await expect.poll(() => readSavedQueue(second.paseoHome, agentId), SETTLE).toEqual([]);
    const restarted = await connect(second.port);
    await restarted.sendMessage(agentId, "RETRIED_NOTE", options);
    await restarted.sendMessage(agentId, "AFTER_RETRY", { activeTurnBehavior: "queue" });

    await expect.poll(() => promptsContaining(root, "AFTER_RETRY"), SETTLE).toHaveLength(1);
    const delivered = await promptsContaining(root, "RETRIED_NOTE");
    expect(delivered).toHaveLength(1);
    expect(delivered[0]).toContain(imageData);
  });
}, 60000);

test("a message the saved timeline holds is not sent again after a crash mid-dispatch", async () => {
  await withDaemons(async ({ root, start, connect }) => {
    const first = await start();
    const client = await connect(first.port);
    const agent = await client.createAgent({
      provider: "codex",
      cwd: first.cwd,
      modeId: "full-access",
    });
    const text = "DELIVERED_ONCE respond with exactly: OK";
    await client.sendMessage(agent.id, text, { messageId: "crashed-delivery" });
    expect((await client.waitForFinish(agent.id, 15000)).status).toBe("idle");
    await client.close();
    await stopFixture(first.child, false);
    // What a daemon leaves when it dies after the provider took a queued message.
    expect(existsSync(path.join(first.paseoHome, "agent-queues"))).toBe(false);
    saveDispatchingMessage(first.paseoHome, agent.id, "crashed-delivery", text);

    const second = await start();
    const restarted = await connect(second.port);

    await expect.poll(() => readSavedQueue(second.paseoHome, agent.id), SETTLE).toEqual([]);
    expect(await promptsContaining(root, "DELIVERED_ONCE")).toHaveLength(1);
    // Reading the saved timeline opened no provider session.
    expect((await restarted.fetchAgent(agent.id))?.agent.status).toBe("closed");
  });
}, 60000);
