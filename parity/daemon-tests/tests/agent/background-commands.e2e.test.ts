// Written for the port. The stand-in for Codex starts a command and ends its turn before the command does.
import { afterEach, beforeEach, expect, test } from "vitest";
import { owner } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  await ctx.cleanup();
});

test("a follower hears of an agent when its last command in the background ends", async () => {
  const { client, daemon } = ctx;
  const agent = (title: string) =>
    client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "full-access", title });
  const lead = await agent("Lead");
  const helper = await agent("Helper");
  const tools = await owner(daemon, lead.id);
  const told = () => daemon.codex.prompts().filter((prompt) => prompt.includes(helper.id));

  await client.sendMessage(helper.id, "Leave running: sleep 10");
  const goingOn = async () => (await client.fetchAgent(helper.id))?.agent.backgroundWork?.count ?? 0;
  await expect.poll(goingOn, { timeout: 7_000 }).toBe(1);
  await client.waitForFinish(helper.id, 10_000);
  await tools.use("subscribe_agent", { agentId: helper.id });
  // Codex says what goes on only after a turn, so this is about the next one.
  await client.sendMessage(helper.id, "Say hello");
  await client.waitForFinish(helper.id, 10_000);
  // The news would take up to two seconds.
  await new Promise((resolve) => setTimeout(resolve, 3_000));
  expect(told()).toEqual([]);

  // The daemon asks every five seconds what still runs.
  await expect.poll(told, { timeout: 20_000 }).toHaveLength(1);
  expect(told()[0]).toContain(`Agent ${helper.id} (Helper) finished.`);
  expect(await goingOn()).toBe(0);
}, 60_000);
