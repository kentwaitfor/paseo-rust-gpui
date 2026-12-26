// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/live-preferences.e2e.test.ts. Only the setup was changed.
// The tests about OpenCode are not here, because they need the real program.
import type { AgentSnapshotPayload } from "@getpaseo/protocol/messages";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { createMessageCollector, type MessageCollector } from "../../support/message-collector.ts";

let ctx: DaemonTestContext;
let collector: MessageCollector;

beforeEach(async () => {
  ctx = await createDaemonTestContext({ claude: true });
  collector = createMessageCollector(ctx.client);
  await ctx.client.fetchAgents({ subscribe: {} });
});

afterEach(async () => {
  collector.unsubscribe();
  await ctx.cleanup();
}, 60_000);

/** Waits for news of this agent, of those since the last `collector.clear()`. */
async function hears(id: string, fits: (agent: AgentSnapshotPayload) => boolean): Promise<void> {
  const heard = () =>
    collector.messages.some(
      (message) =>
        message.type === "agent_update" &&
        message.payload.kind === "upsert" &&
        message.payload.agent.id === id &&
        fits(message.payload.agent),
    );
  await expect.poll(heard, { timeout: 20_000 }).toBe(true);
}

describe.each(["claude", "codex"] as const)("live switching (%s)", { timeout: 60_000 }, (provider) => {
  test("updates agent model without restarting", async () => {
    const { models } = await ctx.client.listProviderModels(provider);
    // The daemon only switches to a model the provider lists.
    const [first, second] = models!.map((model) => model.id);
    const agent = await ctx.client.createAgent({ provider, cwd: ctx.daemon.workDir, model: first! });
    collector.clear();
    await ctx.client.setAgentModel(agent.id, second!);
    await hears(agent.id, ({ model }) => model === second);
  });

  test("live thinking switching works (default -> non-default)", async () => {
    const { models } = await ctx.client.listProviderModels(provider);
    const model = models!.find(({ thinkingOptions }) => thinkingOptions?.length)!;
    const usual = model.defaultThinkingOptionId ?? "default";
    const wanted = model.thinkingOptions!.find((option) => option.id !== usual)!.id;
    const agent = await ctx.client.createAgent({ provider, cwd: ctx.daemon.workDir, model: model.id });
    collector.clear();
    await ctx.client.setAgentThinkingOption(agent.id, wanted);
    await hears(agent.id, ({ thinkingOptionId }) => thinkingOptionId === wanted);
  });
});
