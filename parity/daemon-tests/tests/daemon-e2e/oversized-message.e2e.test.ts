// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/oversized-message.e2e.test.ts.
// Codex is the provider, and the large timeline comes from eight long prompts, not from inside the daemon.
import { describe, test, expect, beforeEach, afterEach } from "vitest";
import { mkdtempSync, rmSync } from "fs";
import { tmpdir } from "os";
import path from "path";
import { WebSocket } from "ws";
import { DaemonClient, type WebSocketLike } from "@getpaseo/client/internal/daemon-client";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let cwd: string;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
  cwd = mkdtempSync(path.join(tmpdir(), "daemon-e2e-"));
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(cwd, { recursive: true, force: true });
}, 60000);

describe("a message larger than the daemon accepts", () => {
  const oversizedImage = { data: "A".repeat(101 * 1024 * 1024), mimeType: "image/png" };

  test("fails the creation and keeps the connection up", async () => {
    const statuses: string[] = [];
    const unsubscribe = ctx.client.subscribeConnectionStatus((state) => {
      statuses.push(state.status);
    });

    await expect(
      ctx.client.createAgent({
        provider: "codex",
        cwd,
        title: "Oversized first message",
        initialPrompt: "Describe these screens.",
        images: [oversizedImage],
      }),
    ).rejects.toThrow(/too large/);
    unsubscribe();

    expect(statuses).toEqual(["connected"]);
    expect((await ctx.client.fetchAgents()).entries).toEqual([]);
  }, 30000);

  test("fails the send and keeps the connection up", async () => {
    const agent = await ctx.client.createAgent({ provider: "codex", cwd, title: "Agent" });
    const statuses: string[] = [];
    const unsubscribe = ctx.client.subscribeConnectionStatus((state) => {
      statuses.push(state.status);
    });

    await expect(
      ctx.client.sendMessage(agent.id, "Describe these screens.", { images: [oversizedImage] }),
    ).rejects.toThrow(/too large/);
    unsubscribe();

    expect(statuses).toEqual(["connected"]);
  }, 30000);
});

test("a direct client receives progress before its large timeline page completes", async () => {
  const agent = await ctx.client.createAgent({ provider: "codex", cwd, title: "Large timeline" });
  const text = "Timeline entry ".repeat(8 * 1024).trim();
  for (let row = 0; row < 8; row++) {
    await ctx.client.sendMessage(agent.id, text);
    expect((await ctx.client.waitForFinish(agent.id, 10_000)).status).toBe("idle");
  }

  const receivedMessageSizes: number[] = [];
  const client = new DaemonClient({
    url: ctx.daemon.url,
    clientId: "timeline-wire-progress",
    clientType: "browser",
    webSocketFactory: (url) => {
      const ws = new WebSocket(url);
      ws.addEventListener("message", (event) => {
        receivedMessageSizes.push(
          typeof event.data === "string"
            ? Buffer.byteLength(event.data)
            : (event.data as Buffer).byteLength,
        );
      });
      return ws as unknown as WebSocketLike;
    },
  });

  try {
    await client.connect();
    receivedMessageSizes.length = 0;
    const timeline = await client.fetchAgentTimeline(agent.id, {
      direction: "tail",
      limit: 40,
      wholeTurns: true,
    });
    const messages = timeline.entries.filter(({ item }) => item.type === "user_message");
    expect(messages).toHaveLength(8);
    for (const { item } of messages) {
      expect(item.type === "user_message" && item.text === text).toBe(true);
    }
    // The client can only observe liveness when a whole WebSocket message arrives.
    // A single message carrying the entire page hides progress on slow links.
    expect(Math.max(...receivedMessageSizes)).toBeLessThanOrEqual(512 * 1024);
  } finally {
    await client.close();
  }
});
