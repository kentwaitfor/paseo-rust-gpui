// Not from Paseo. An agent shows the options that its provider opened with, not those it was asked for.
import { afterEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let context: DaemonTestContext | undefined;

afterEach(() => context?.cleanup());

test.each([
  { provider: "codex", model: "gpt-5.4", modeId: "auto", asked: { service_tier: "fast" }, runs: { service_tier: "default" } },
  { provider: "claude", model: "claude-haiku-4-5", modeId: "default", asked: { fast_mode: true }, runs: { fast_mode: false } },
])("an agent of $provider opens without a speed that its model lacks", { timeout: 60_000 }, async (it) => {
  context = await createDaemonTestContext({ claude: it.provider === "claude" });
  const { client, daemon } = context;
  const { provider, model, modeId, asked, runs } = it;
  const made = await client.createAgent({ provider, model, modeId, cwd: daemon.workDir, providerOptions: asked });
  expect(made.options).toMatchObject(runs);
  await client.refreshAgent(made.id);
  expect((await client.fetchAgent(made.id))?.agent.options).toMatchObject(runs);
});
