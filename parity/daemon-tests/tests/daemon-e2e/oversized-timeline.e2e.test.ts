// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/oversized-timeline.e2e.test.ts.
// Paseo adds the entries to the daemon's own timeline. Here a tool of Codex returns the pictures.
import { expect, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

// #2220: a timeline page is one WebSocket message, so a few huge entries used to close the socket.
test.each([40, 0])(
  "fetching image-heavy history with limit %i keeps the direct connection usable",
  async (limit) => {
    const ctx = await createDaemonTestContext();
    try {
      const agent = await ctx.client.createAgent({ provider: "codex", cwd: ctx.daemon.workDir });
      for (let index = 0; index < 5; index += 1) {
        await ctx.client.sendMessage(agent.id, `SCREENSHOT ${14 * 1024 * 1024}`);
        expect((await ctx.client.waitForFinish(agent.id, 20_000)).status).toBe("idle");
      }

      const page = await ctx.client.fetchAgentTimeline(agent.id, { direction: "tail", limit });
      const screenshots = page.entries.filter((entry) => entry.item.type === "tool_call");
      expect(screenshots).toHaveLength(5);
      for (const entry of screenshots) {
        expect(Buffer.byteLength(JSON.stringify(entry.item))).toBeLessThanOrEqual(64 * 1024);
      }

      const next = await ctx.client.fetchAgentTimeline(agent.id, { direction: "tail", limit: 1 });
      expect(next.entries).toHaveLength(1);
    } finally {
      await ctx.cleanup();
    }
  },
  60_000,
);
