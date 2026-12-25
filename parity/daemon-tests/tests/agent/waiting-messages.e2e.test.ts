// Written for the port. Paseo tests this in the browser, in packages/app/e2e/browser/composer-queue.spec.ts, "a message
// queued by another agent can be cancelled but not edited": the app decides by the sender that the daemon names.
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { owner } from "../../support/agent-tools.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  await ctx.cleanup();
});

async function agent(title: string): Promise<string> {
  const { id } = await ctx.client.createAgent({ provider: "codex", cwd: ctx.daemon.workDir, modeId: "auto", title });
  return id;
}

async function keepBusy(id: string): Promise<void> {
  await ctx.client.sendMessage(id, "Run: sleep 30");
  await expect.poll(async () => (await ctx.client.fetchAgent(id))?.agent.status).toBe("running");
}

async function waiting(id: string) {
  const { items } = await ctx.client.listAgentQueue(id);
  return items.map(({ text, sender }) => ({ text, sender }));
}

test("a waiting message says who wrote it", async () => {
  const { client, daemon } = ctx;
  const writer = await agent("Writer");
  const reader = await agent("Reader");
  daemon.codex.hold("turn/completed");
  await keepBusy(reader);

  await client.sendAgentMessage(reader, "From the user", { activeTurnBehavior: "queue" });
  await client.sendAgentMessage(reader, "From an agent", { sourceAgentId: writer, activeTurnBehavior: "queue" });
  const tools = await owner(daemon, writer);
  await tools.use("send_agent_prompt", { agentId: reader, prompt: "With a tool", activeTurnBehavior: "queue" });

  const fromWriter = { kind: "agent_message", agentId: writer, title: "Writer" };
  expect(await waiting(reader)).toEqual([
    { text: "From the user", sender: { kind: "user" } },
    { text: expect.stringContaining("From an agent"), sender: fromWriter },
    { text: expect.stringContaining("With a tool"), sender: fromWriter },
  ]);
  const { items } = await client.listAgentQueue(reader);
  const taken = await client.withdrawAgentQueueItem(reader, items[1]!.id);
  expect(taken).toMatchObject({ withdrawn: true, item: { sender: fromWriter } });
});

test("waiting news of another agent says whose it is and what happened", async () => {
  const { client, daemon } = ctx;
  const worker = await agent("Worker");
  const lead = await agent("Lead");
  const tools = await owner(daemon, lead);
  await tools.use("subscribe_agent", { agentId: worker });
  daemon.codex.hold("turn/completed");
  await keepBusy(lead);

  daemon.codex.failOnce("turn/start", "No turn today", "Say hello");
  await client.sendMessage(worker, "Say hello").catch(() => {});
  // The daemon gathers such news for two seconds before the agent hears it.
  await expect.poll(async () => (await waiting(lead)).map(({ sender }) => sender), { timeout: 10_000 }).toEqual([
    { kind: "agent_notification", agentId: worker, serverId: expect.any(String), title: "Worker", event: "errored" },
  ]);
});
