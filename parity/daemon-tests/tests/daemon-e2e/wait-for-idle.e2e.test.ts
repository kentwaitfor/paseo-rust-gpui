// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/wait-for-idle.e2e.test.ts.
// The tests with Claude use the real `claude` with a scripted model, the others the stand-in for Codex.
// - "rapid fire" uses Codex. On 0.22.4 the real `claude` ends in an error when messages interrupt it while it starts. The
//   test now also asks for the agent's events, because in Paseo's own setup it fails without them.
// - "first idle edge" starts the second run when another client hears that the agent is idle, not from inside the daemon.
//   It uses a mode that Codex has.
// - The replaced turn runs a command of 1 second, not 5: the stand-in really runs it, and Paseo's fake takes 0.25 s.
import { test, expect, beforeEach, afterEach } from "vitest";
import { mkdtempSync, rmSync } from "fs";
import { tmpdir } from "os";
import path from "path";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { createMessageCollector, type MessageCollector } from "../../support/message-collector.ts";

function tmpCwd(): string {
  return mkdtempSync(path.join(tmpdir(), "wait-for-idle-e2e-"));
}

/**
 * Tests for waitForFinish edge cases.
 * Uses haiku for speed. Allow higher timeouts in CI / congested environments.
 */
let ctx: DaemonTestContext;
let collector: MessageCollector;

beforeEach(async () => {
  ctx = await createDaemonTestContext({ claude: true });
  collector = createMessageCollector(ctx.client);
});

afterEach(async () => {
  collector.unsubscribe();
  await ctx.cleanup();
}, 30000);

test("waitForFinish immediately after sendMessage", async () => {
  const cwd = tmpCwd();

  const agent = await ctx.client.createAgent({
    provider: "claude",
    model: "haiku",
    cwd,
    title: "Immediate Wait Test",
    modeId: "bypassPermissions",
  });

  // This was the original bug: waitForFinish returned old idle states
  collector.clear();
  await ctx.client.sendMessage(agent.id, "Say 'hello'");
  const state = await ctx.client.waitForFinish(agent.id, 30000);

  expect(state.status).toBe("idle");

  await ctx.client.deleteAgent(agent.id);
  rmSync(cwd, { recursive: true, force: true });
}, 45000);

test("rapid fire messages then single wait", async () => {
  const cwd = tmpCwd();

  const agent = await ctx.client.createAgent({
    provider: "codex",
    cwd,
    title: "Rapid Fire Test",
    modeId: "full-access",
  });

  // Send 3 messages without waiting - tests that waitForFinish
  // finds the idle AFTER the last running state
  await ctx.client.observeTimeline([agent.id]).ready;
  collector.clear();
  await ctx.client.sendMessage(agent.id, "Say 'one'");
  await ctx.client.sendMessage(agent.id, "Say 'two'");
  await ctx.client.sendMessage(agent.id, "Say 'three'");

  const state = await ctx.client.waitForFinish(agent.id, 30000);
  expect(state.status).toBe("idle");

  // Verify all 3 messages were recorded
  const userMessages = collector.messages.filter(
    (m) =>
      m.type === "agent_stream" &&
      m.payload.agentId === agent.id &&
      m.payload.event.type === "timeline" &&
      m.payload.event.item.type === "user_message",
  );
  expect(userMessages.length).toBe(3);

  await ctx.client.deleteAgent(agent.id);
  rmSync(cwd, { recursive: true, force: true });
}, 45000);

test("two agents: waitForFinish filters by agent", async () => {
  const cwd1 = tmpCwd();
  const cwd2 = tmpCwd();

  const agent1 = await ctx.client.createAgent({
    provider: "claude",
    model: "haiku",
    cwd: cwd1,
    title: "Agent 1",
    modeId: "bypassPermissions",
  });

  const agent2 = await ctx.client.createAgent({
    provider: "claude",
    model: "haiku",
    cwd: cwd2,
    title: "Agent 2",
    modeId: "bypassPermissions",
  });

  // Start both agents
  collector.clear();
  await ctx.client.sendMessage(agent1.id, "Say 'agent one'");
  await ctx.client.sendMessage(agent2.id, "Say 'agent two'");

  // Wait for each - should not be confused by the other's state
  const state2 = await ctx.client.waitForFinish(agent2.id, 30000);
  expect(state2.status).toBe("idle");
  expect(state2.final?.id).toBe(agent2.id);

  const state1 = await ctx.client.waitForFinish(agent1.id, 30000);
  expect(state1.status).toBe("idle");
  expect(state1.final?.id).toBe(agent1.id);

  await ctx.client.deleteAgent(agent1.id);
  await ctx.client.deleteAgent(agent2.id);
  rmSync(cwd1, { recursive: true, force: true });
  rmSync(cwd2, { recursive: true, force: true });
}, 60000);

test("waitForFinish resolves first idle edge even if a new run starts immediately after", async () => {
  const cwd = tmpCwd();
  const secondary = new DaemonClient({ url: ctx.daemon.url });

  await secondary.connect();
  await secondary.fetchAgents({ subscribe: {} });

  const agent = await ctx.client.createAgent({
    provider: "codex",
    cwd,
    title: "Idle Edge Coherence",
    modeId: "full-access",
  });

  let sawRunning = false;
  let spawnedSecondRun = false;
  let secondRunDrain: Promise<void> | null = null;
  const unsubscribe = secondary.on("agent_update", ({ payload }) => {
    if (payload.kind !== "upsert" || payload.agent.id !== agent.id) return;
    if (payload.agent.status === "running") {
      sawRunning = true;
      return;
    }
    if (payload.agent.status !== "idle" || !sawRunning || spawnedSecondRun) return;

    spawnedSecondRun = true;
    secondRunDrain = (async () => {
      await secondary.sendMessage(agent.id, "Reply with exactly: done.");
      await secondary.waitForFinish(agent.id, 5_000);
    })();
  });

  try {
    await ctx.client.sendMessage(agent.id, "Reply with exactly: first");
    const state = await ctx.client.waitForFinish(agent.id, 30000);

    expect(spawnedSecondRun).toBe(true);
    expect(state.status).toBe("idle");
    expect(state.final?.status === "idle" || state.final?.status === "running").toBe(true);
    expect(state.error).toBeNull();
  } finally {
    unsubscribe();
    await secondRunDrain;
    await secondary.close();
    await ctx.client.deleteAgent(agent.id);
    rmSync(cwd, { recursive: true, force: true });
  }
}, 60000);

test("waitForFinish stays blocked when sendMessage transactionally replaces a running turn", async () => {
  const cwd = tmpCwd();
  const secondary = new DaemonClient({ url: ctx.daemon.url });

  const agent = await ctx.client.createAgent({
    provider: "codex",
    model: "gpt-5.4-mini",
    thinkingOptionId: "low",
    modeId: "full-access",
    cwd,
    title: "Transactional Replacement Wait",
  });

  try {
    await secondary.connect();
    await secondary.fetchAgents({ subscribe: {} });

    await ctx.client.sendMessage(agent.id, "Run: sleep 1");
    await ctx.client.waitForAgentUpsert(
      agent.id,
      (snapshot) => snapshot.status === "running",
      5_000,
    );

    const waitPromise = ctx.client.waitForFinish(agent.id, 5_000);

    await secondary.sendMessage(agent.id, "Run: sleep 1");
    await secondary.waitForAgentUpsert(
      agent.id,
      (snapshot) => snapshot.status === "running",
      5_000,
    );

    const prematureResolution = await Promise.race([
      waitPromise.then(() => "resolved"),
      new Promise<"pending">((resolve) => setTimeout(() => resolve("pending"), 100)),
    ]);
    expect(prematureResolution).toBe("pending");

    const finalState = await waitPromise;
    expect(finalState.status).toBe("idle");
  } finally {
    await secondary.close();
    await ctx.client.deleteAgent(agent.id);
    rmSync(cwd, { recursive: true, force: true });
  }
}, 30000);
