// A second Stop, at least two seconds after the first one, ends a Codex program that does not react to the first.
// Paseo 0.22.4 tests this inside packages/server/src/server/agent/providers/codex-app-server-agent.test.ts, with a
// program that only exists in the test. Here it is a real one, and the daemon is asked from the outside.
import { setTimeout as delay } from "node:timers/promises";
import { expect, test } from "vitest";
import { isRunning } from "../../support/codex-stand-in.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const UNTIL_FORCE_MS = 2_100;

async function withRunningAgent(use: (context: DaemonTestContext, agent: string) => Promise<void>): Promise<void> {
  const context = await createDaemonTestContext();
  const { codex } = context.daemon;
  try {
    const agent = await context.client.createAgent({ config: { provider: "codex", cwd: context.daemon.workDir } });
    await context.client.sendMessage(agent.id, "Say hello");
    expect((await context.client.waitForFinish(agent.id, 10_000)).status).toBe("idle");
    await use(context, agent.id);
  } finally {
    for (const method of ["turn/interrupt", "turn/start", "exit"]) codex.release(method);
    await context.cleanup();
  }
}

/** The program of the only agent. */
const program = ({ daemon }: DaemonTestContext) => daemon.codex.requests("thread/start", "thread/resume").at(-1)?.pid ?? 0;

async function hang(context: DaemonTestContext, agent: string): Promise<void> {
  const { codex } = context.daemon;
  codex.hold("turn/interrupt");
  await context.client.sendMessage(agent, "HOLD_CHILD");
  await codex.arrived("turn/start", 2);
  await context.client.waitForAgentUpsert(agent, ({ status }) => status === "running", 5_000);
}

async function answersAgain(context: DaemonTestContext, agent: string): Promise<void> {
  const { client, daemon } = context;
  await client.sendMessage(agent, "respond with exactly: back again");
  const finished = await client.waitForFinish(agent, 10_000);
  expect(finished).toMatchObject({ status: "idle", lastMessage: "back again" });
  expect(daemon.codex.requests("thread/resume").length).toBeGreaterThan(0);
}

test.each([false, true])("a second Stop ends a Codex program that hangs (it ignores the end: %s)", async (stubborn) => {
  await withRunningAgent(async (context, agent) => {
    const { client, daemon } = context;
    await hang(context, agent);
    const hung = program(context);
    if (stubborn) daemon.codex.hold("exit");
    const first = client.cancelAgent(agent);
    await daemon.codex.arrived("turn/interrupt");
    await delay(UNTIL_FORCE_MS);
    expect(isRunning(hung)).toBe(true);
    await Promise.all([first, client.cancelAgent(agent)]);
    expect(isRunning(hung)).toBe(false);
    const after = (await client.fetchAgent({ agentId: agent }))?.agent;
    expect(after).toMatchObject({ status: "idle", attentionReason: "finished" });
    expect(after?.lastError).toBeUndefined();
    daemon.codex.release("exit");
    daemon.codex.release("turn/interrupt");
    await answersAgain(context, agent);
    expect(program(context)).not.toBe(hung);
  });
}, 40_000);

test("two quick Stops are one", async () => {
  await withRunningAgent(async (context, agent) => {
    const { client, daemon } = context;
    await hang(context, agent);
    const hung = program(context);
    const stops = [client.cancelAgent(agent), client.cancelAgent(agent)];
    await delay(UNTIL_FORCE_MS);
    expect(isRunning(hung)).toBe(true);
    expect(daemon.codex.requests("turn/interrupt")).toHaveLength(1);
    daemon.codex.release("turn/interrupt");
    await Promise.all(stops);
    expect((await client.fetchAgent({ agentId: agent }))?.agent.status).toBe("idle");
    expect(isRunning(hung)).toBe(true);
  });
}, 40_000);

test("after a Stop that Codex refused, the next one ends the program at once", async () => {
  await withRunningAgent(async (context, agent) => {
    const { client, daemon } = context;
    await hang(context, agent);
    const hung = program(context);
    daemon.codex.failOnce("turn/interrupt", "not now");
    daemon.codex.release("turn/interrupt");
    await expect(client.cancelAgent(agent)).rejects.toThrow();
    expect((await client.fetchAgent({ agentId: agent }))?.agent.status).toBe("running");
    expect(isRunning(hung)).toBe(true);
    await client.cancelAgent(agent);
    expect(isRunning(hung)).toBe(false);
    expect((await client.fetchAgent({ agentId: agent }))?.agent.status).toBe("idle");
    expect(daemon.codex.requests("turn/interrupt")).toHaveLength(1);
    await answersAgain(context, agent);
  });
}, 40_000);

test("a second Stop ends a Codex program that does not begin the turn", async () => {
  await withRunningAgent(async (context, agent) => {
    const { client, daemon } = context;
    daemon.codex.hold("turn/start");
    const sent = client.sendMessage(agent, "HOLD_CHILD").catch((error: unknown) => error);
    await daemon.codex.arrived("turn/start", 2);
    const hung = program(context);
    const first = client.cancelAgent(agent);
    await delay(UNTIL_FORCE_MS);
    expect(isRunning(hung)).toBe(true);
    await Promise.all([first, client.cancelAgent(agent)]);
    expect(isRunning(hung)).toBe(false);
    const after = (await client.fetchAgent({ agentId: agent }))?.agent;
    expect(after).toMatchObject({ status: "idle", attentionReason: "finished" });
    expect(after?.lastError).toBeUndefined();
    expect(String(await sent)).toContain("run was canceled before its turn started; its prompt was not delivered");
    daemon.codex.release("turn/start");
    await answersAgain(context, agent);
  });
}, 40_000);
