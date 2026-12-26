// How long an agent shows why its last turn failed. This is our own test. It compares the port with Paseo 0.22.4.
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const FAILED = "Requested stand-in failure";

let context: DaemonTestContext;
let agent: string;
const lastError = async () => (await context.client.fetchAgent(agent))?.agent.lastError;

beforeEach(async () => {
  context = await createDaemonTestContext();
  const { client, daemon } = context;
  const created = await client.createAgent({
    provider: "codex",
    cwd: daemon.workDir,
    modeId: "full-access",
    initialPrompt: "Emit a turn failure.",
  });
  agent = created.id;
  await client.waitForFinish(agent, 15_000);
});

afterEach(() => context.cleanup());

test("a refresh of an open agent keeps the last error", async () => {
  expect(await lastError()).toBe(FAILED);
  await context.client.refreshAgent(agent);
  expect(await lastError()).toBe(FAILED);
}, 30_000);

test("a refresh of an archived agent forgets the last error", async () => {
  await context.client.archiveAgent(agent);
  expect(await lastError()).toBe(FAILED);
  await context.client.refreshAgent(agent);
  expect(await lastError()).toBeUndefined();
}, 30_000);

test("another mode after a restart forgets the last error", async () => {
  await context.daemon.restart();
  await expect.poll(lastError, { timeout: 15_000 }).toBe(FAILED);
  await context.client.setAgentMode(agent, "read-only");
  expect(await lastError()).toBeUndefined();
}, 30_000);
