// What a client reads after it takes an agent's thinking level away, so that the provider chooses it. This is our own
// test. It compares the port with Paseo 0.22.4.
import { mkdtemp, realpath, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let root: string;
let context: DaemonTestContext;
let agent: string;

const start = () => createDaemonTestContext({ paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") });

beforeEach(async () => {
  root = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-thinking-level-")));
  context = await start();
  const config = { provider: "codex", cwd: context.daemon.workDir, modeId: "auto", thinkingOptionId: "high" };
  agent = (await context.client.createAgent({ config, initialPrompt: "Say hello" })).id;
  await context.client.waitForFinish(agent, 10_000);
});

afterEach(async () => {
  await context.cleanup();
  await rm(root, { recursive: true, force: true });
});

async function read() {
  const found = (await context.client.fetchAgent({ agentId: agent }))?.agent;
  return {
    chosen: found?.thinkingOptionId,
    used: found?.effectiveThinkingOptionId,
    runtime: found?.runtimeInfo?.thinkingOptionId,
    saved: found?.persistence?.metadata?.thinkingOptionId,
  };
}

test("the level is gone, also after a restart", async () => {
  expect(await read()).toEqual({ chosen: "high", used: "high", runtime: "high", saved: "high" });
  await context.client.setAgentThinkingOption(agent, null);
  const gone = { chosen: null, used: null, runtime: null, saved: "high" };
  expect(await read()).toEqual(gone);
  await context.cleanup();
  context = await start();
  expect(await read()).toEqual(gone);
}, 30_000);

test("the saved details follow with the next mode or turn", async () => {
  await context.client.setAgentThinkingOption(agent, "low");
  expect(await read()).toEqual({ chosen: "low", used: "low", runtime: "low", saved: "high" });
  await context.client.setAgentMode(agent, "full-access");
  expect(await read()).toMatchObject({ saved: "low" });
  await context.client.setAgentThinkingOption(agent, null);
  await context.client.sendMessage(agent, "Say hello");
  await context.client.waitForFinish(agent, 10_000);
  expect(await read()).toEqual({ chosen: null, used: null, runtime: null, saved: null });
}, 30_000);

test("a level that Codex chose stays in the saved details", async () => {
  const { client, daemon } = context;
  const config = { provider: "codex", cwd: daemon.workDir, modeId: "auto" };
  agent = (await client.createAgent({ config, initialPrompt: "Say hello" })).id;
  await client.waitForFinish(agent, 10_000);
  const before = await read();
  expect(before).toMatchObject({ chosen: null, saved: expect.any(String) });
  await client.setAgentMode(agent, "full-access");
  expect(await read()).toEqual(before);
}, 30_000);

test("an agent that has not worked yet keeps its model and level over a restart", async () => {
  const config = { provider: "codex", cwd: context.daemon.workDir, modeId: "auto" };
  agent = (await context.client.createAgent({ config })).id;
  const runtime = async () => (await context.client.fetchAgent({ agentId: agent }))?.agent.runtimeInfo;
  const before = { levels: await read(), runtime: await runtime() };
  expect(before.runtime).toMatchObject({ model: expect.any(String), sessionId: null });
  await context.cleanup();
  context = await start();
  expect({ levels: await read(), runtime: await runtime() }).toEqual(before);
}, 30_000);

test("the key for the usage follows the model", async () => {
  const { client } = context;
  const usage = async () => (await client.fetchAgent({ agentId: agent }))?.agent.usageScopeKey?.split(":");
  const [key, first] = (await usage()) ?? [];
  expect(first).not.toBe("unknown");
  await client.setAgentModel(agent, "unknown");
  expect(await usage()).toEqual([key, "unknown"]);
}, 30_000);
