// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/claude-live-usage.e2e.test.ts. What changed:
// - The real `claude` runs, with a model that waits before it ends its answer. Paseo's test puts the messages of
//   `claude` into the daemon.
import { afterEach, describe, expect, test } from "vitest";
import {
  createDaemonTestContext,
  type DaemonTestContext,
} from "../../support/daemon-test-context.ts";
import { OwnModel, send } from "../../support/own-model.ts";

describe("daemon E2E (claude live usage)", () => {
  let ctx: DaemonTestContext | undefined;
  let model: OwnModel | undefined;

  afterEach(async () => {
    await ctx?.cleanup();
    await model?.stop();
  });

  test("publishes renderable active context usage through agent_update", async () => {
    let finish = () => {};
    const mayFinish = new Promise<void>((resolve) => (finish = resolve));
    model = await OwnModel.start("/v1/messages", async (response) => {
      send(response, [
        {
          type: "message_start",
          message: {
            id: "msg_live_usage",
            type: "message",
            role: "assistant",
            model: "claude-sonnet-4-6",
            content: [],
            stop_reason: null,
            stop_sequence: null,
            usage: {
              input_tokens: 100,
              cache_creation_input_tokens: 20,
              cache_read_input_tokens: 30,
              output_tokens: 0,
            },
          },
        },
        { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
        { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "done" } },
        { type: "content_block_stop", index: 0 },
        {
          type: "message_delta",
          delta: { stop_reason: "end_turn", stop_sequence: null },
          usage: { output_tokens: 25 },
        },
      ]);
      await mayFinish;
      send(response, [{ type: "message_stop" }]);
    });
    ctx = await createDaemonTestContext({ claude: true, env: { ANTHROPIC_BASE_URL: model.url } });
    const { client } = ctx;

    try {
      const agent = await client.createAgent({
        provider: "claude",
        model: "claude-sonnet-4-6",
        cwd: ctx.daemon.workDir,
        title: "Claude live usage",
      });

      await client.sendMessage(agent.id, "Report live usage");

      const activeSnapshot = await client.waitForAgentUpsert(
        agent.id,
        (snapshot) =>
          snapshot.status === "running" &&
          snapshot.lastUsage?.contextWindowMaxTokens === 200_000 &&
          snapshot.lastUsage.contextWindowUsedTokens === 175,
        10_000,
      );

      expect(activeSnapshot.lastUsage).toEqual({
        contextWindowMaxTokens: 200_000,
        contextWindowUsedTokens: 175,
      });

      finish();
      const finalState = await client.waitForFinish(agent.id, 10_000);
      expect(finalState.status).toBe("idle");
    } finally {
      finish();
    }
  });
});
