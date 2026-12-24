// After Paseo 0.22.4, packages/server/src/server/agent/providers/claude/agent.context-usage.local.e2e.test.ts.
// What changed:
// - The usage is read from a client's events and from the agent. Paseo's test reads it from the provider itself.
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { expect, test } from "vitest";
import { createDaemonTestContext } from "../../../../support/daemon-test-context.ts";
import { OwnModel, send } from "../../../../support/own-model.ts";

// Exercise the real Claude Code process against a local Messages API fixture.
// The input counter's location is the only difference between the two backends.
test.each([
  { placement: "start", cacheTokens: 0 },
  { placement: "delta", cacheTokens: 0 },
  { placement: "start", cacheTokens: 1_000 },
  { placement: "delta", cacheTokens: 1_000 },
  { placement: "start", cacheTokens: 0, model: "glm-5.2[1m]" },
  { placement: "start", cacheTokens: 0, model: "sonnet", resolvedModel: "glm-5.2[1m]" },
])(
  "counts $placement input and $cacheTokens cached tokens through Claude Code ($model)",
  async ({ placement, cacheTokens, model = "claude-sonnet-4-6", resolvedModel = model }) => {
    const server = await OwnModel.start("/v1/messages", (response, index) => {
      const inputTokens = 20_236 + index;
      send(response, [
        {
          type: "message_start",
          message: {
            id: `msg_context_usage_${index + 1}`,
            type: "message",
            role: "assistant",
            model: resolvedModel,
            content: [],
            stop_reason: null,
            stop_sequence: null,
            usage: {
              input_tokens: placement === "start" ? inputTokens : 0,
              output_tokens: 0,
              cache_creation_input_tokens: 0,
              cache_read_input_tokens: cacheTokens,
            },
          },
        },
        { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
        { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "hello" } },
        { type: "content_block_stop", index: 0 },
        {
          type: "message_delta",
          delta: { stop_reason: "end_turn", stop_sequence: null },
          usage: {
            output_tokens: 64,
            ...(placement === "delta" ? { input_tokens: inputTokens } : {}),
          },
        },
        { type: "message_stop" },
      ]);
    });
    const ctx = await createDaemonTestContext({
      claude: true,
      env: { ANTHROPIC_BASE_URL: server.url },
    });
    const { client, daemon } = ctx;
    try {
      const configDir = path.join(daemon.userHome, ".claude");
      await mkdir(configDir, { recursive: true });
      await writeFile(
        path.join(configDir, "settings.json"),
        JSON.stringify({ env: { ANTHROPIC_DEFAULT_SONNET_MODEL: resolvedModel } }),
      );
      const agent = await client.createAgent({
        provider: "claude",
        cwd: daemon.workDir,
        model,
        title: "Context usage",
      });
      const completed: unknown[] = [];
      client.subscribeAgentTimeline(agent.id, (message) => {
        if (message.type !== "agent_stream") return;
        const { event } = message.payload;
        if (event.type === "turn_completed") completed.push(event.usage);
      });
      const updates: unknown[] = [];
      client.on("agent_update", ({ payload }) => {
        if (payload.kind === "upsert" && payload.agent.id === agent.id) {
          updates.push(payload.agent.lastUsage);
        }
      });

      for (let turn = 0; turn < 2; turn++) {
        await client.sendMessage(agent.id, "say hello");
        expect((await client.waitForFinish(agent.id, 20_000)).status).toBe("idle");
        const expectedTokens = 20_236 + turn + cacheTokens + 64;
        await expect.poll(() => completed).toHaveLength(turn + 1);
        expect(completed[turn]).toMatchObject({
          inputTokens: 20_236 + turn,
          outputTokens: 64,
          cachedInputTokens: cacheTokens,
          contextWindowUsedTokens: expectedTokens,
        });
        expect(updates).toContainEqual(
          expect.objectContaining({
            contextWindowUsedTokens: expectedTokens,
            contextWindowMaxTokens: resolvedModel.endsWith("[1m]") ? 1_000_000 : 200_000,
          }),
        );
      }
      expect(server.requests).toHaveLength(2);
    } finally {
      await ctx.cleanup();
      await server.stop();
    }
  },
  60_000,
);
