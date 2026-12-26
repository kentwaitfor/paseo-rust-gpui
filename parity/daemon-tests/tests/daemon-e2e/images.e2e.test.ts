// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/images.e2e.test.ts. Only the setup was changed. The tests
// also look at what the model got, and ask for the agent's events, see agent-basics.e2e.test.ts.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { createMessageCollector, type MessageCollector } from "../../support/message-collector.ts";
import { OwnModel, send } from "../../support/own-model.ts";

/** A red picture of one pixel. */
const PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

let ctx: DaemonTestContext;
let model: OwnModel;
let collector: MessageCollector;

beforeEach(async () => {
  model = await OwnModel.start("/v1/messages", (response) => {
    const usage = { input_tokens: 1, output_tokens: 1 };
    const message = { id: "msg_1", type: "message", role: "assistant", model: "claude", content: [], usage };
    send(response, [
      { type: "message_start", message },
      { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
      { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "A picture." } },
      { type: "content_block_stop", index: 0 },
      { type: "message_delta", delta: { stop_reason: "end_turn", stop_sequence: null }, usage },
      { type: "message_stop" },
    ]);
  });
  ctx = await createDaemonTestContext({ claude: true, env: { ANTHROPIC_BASE_URL: model.url } });
  collector = createMessageCollector(ctx.client);
});

afterEach(async () => {
  collector.unsubscribe();
  await ctx.cleanup();
  await model.stop();
}, 60_000);

describe("sendImages", () => {
  test.each([
    ["sends message with image attachment to Claude agent", ["image/png"]],
    ["sends message with multiple image attachments", ["image/png", "image/jpeg"]],
  ])(
    "%s",
    async (_, types) => {
      const agent = await ctx.client.createAgent({ provider: "claude", cwd: ctx.daemon.workDir });
      expect(agent.provider).toBe("claude");
      await ctx.client.observeTimeline([agent.id]).ready;
      const images = types.map((mimeType) => ({ data: PNG, mimeType }));
      await ctx.client.sendMessage(agent.id, "Describe the images.", { images });

      const finalState = await ctx.client.waitForFinish(agent.id, 30_000);
      expect(finalState.status).toBe("idle");
      expect(finalState.final?.lastError).toBeUndefined();

      const events = () =>
        collector.messages.flatMap((message) =>
          message.type === "agent_stream" && message.payload.agentId === agent.id ? [message.payload.event] : [],
        );
      // The end of the turn may arrive after the answer to `waitForFinish`.
      await expect.poll(() => events().map((event) => event.type)).toContain("turn_completed");
      const items = events().flatMap((event) => (event.type === "timeline" ? [event.item] : []));
      expect(items.some((item) => item.type === "assistant_message" && item.text.length > 0)).toBe(true);

      const got = model.requests.at(-1)?.match(/"type":"image"/g);
      expect(got).toHaveLength(types.length);
      await ctx.client.deleteAgent(agent.id);
    },
    60_000,
  );
});
