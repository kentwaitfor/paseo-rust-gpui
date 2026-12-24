// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/timeline-reconnect-contract.e2e.test.ts.
// Paseo sends unfinished text with a method that only this test calls: no daemon of 0.22.4 sends text without a sequence
// number. Here Codex really writes a message while a client leaves and comes back. So each part of the text has a number,
// and the cursors come from what the client saw last. A second client tells when the daemon got the text.
import type { AgentTimelineItem } from "@getpaseo/protocol/agent-types";
import type { SessionOutboundMessage } from "@getpaseo/protocol/messages";
import { afterEach, beforeEach, expect, onTestFinished, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createContextWithTimelines, type SeededContext } from "../../support/saved-timeline.ts";

const ROWS = 120;

let ctx: SeededContext;
let agentId: string;

beforeEach(async () => {
  const committed = Array.from({ length: ROWS }, (_, index): AgentTimelineItem => ({
    type: "assistant_message",
    text: `committed row ${index + 1}`,
  }));
  ctx = await createContextWithTimelines([committed]);
  [agentId] = ctx.agentIds;
});

afterEach(async () => {
  await ctx.cleanup();
}, 60_000);

async function connect(): Promise<{ client: DaemonClient; messages: SessionOutboundMessage[] }> {
  const client = new DaemonClient({ url: ctx.daemon.url });
  onTestFinished(() => client.close());
  await client.connect();
  const messages: SessionOutboundMessage[] = [];
  const subscription = client.observeTimeline([agentId]);
  subscription.subscribe({
    snapshot() {},
    update(message) {
      messages.push(message);
    },
  });
  await subscription.ready;
  return { client, messages };
}

function assistantText(messages: SessionOutboundMessage[]): string {
  return messages
    .flatMap((message) => {
      if (message.type !== "agent_stream" || message.payload.event.type !== "timeline") return [];
      const { item } = message.payload.event;
      return item.type === "assistant_message" ? [item.text] : [];
    })
    .join("");
}

/** Leaves the client's cursor behind the first part of an unfinished message. */
async function writePartAndDisconnect() {
  const watcher = await connect();
  const primary = await connect();
  await primary.client.sendMessage(agentId, "SAY_WHAT_THE_TEST_SAYS");
  ctx.daemon.codex.say("partial before disconnect");
  await expect.poll(() => assistantText(primary.messages), { timeout: 5_000 }).toBe("partial before disconnect");
  await expect.poll(() => assistantText(watcher.messages), { timeout: 5_000 }).toBe("partial before disconnect");
  const baseline = await primary.client.fetchAgentTimeline(agentId, {
    direction: "tail",
    limit: 0,
    projection: "canonical",
  });
  const { epoch, endCursor } = baseline;
  expect(epoch).not.toBe("");
  expect(endCursor?.epoch).toBe(epoch);
  expect(endCursor!.seq).toBeGreaterThan(ROWS);
  await primary.client.close();
  return { watcher, epoch, seq: endCursor!.seq };
}

test("reconnect catches up committed rows without replaying a provisional seed", async () => {
  const { watcher, epoch, seq } = await writePartAndDisconnect();

  ctx.daemon.codex.say(", finalized while disconnected");
  const text = "partial before disconnect, finalized while disconnected";
  await expect.poll(() => assistantText(watcher.messages), { timeout: 5_000 }).toBe(text);

  const { client, messages } = await connect();
  await client.fetchAgents({ subscribe: {} });
  expect(assistantText(messages)).toBe("");

  const catchUp = await client.fetchAgentTimeline(agentId, {
    direction: "after",
    cursor: { epoch, seq },
    limit: 0,
    projection: "canonical",
  });
  expect(catchUp.epoch).toBe(epoch);
  expect(catchUp.reset).toBe(false);
  expect(catchUp.staleCursor).toBe(false);
  expect(catchUp.gap).toBe(false);
  expect(catchUp.entries).toHaveLength(1);
  expect(catchUp.startCursor).toEqual({ epoch, seq: seq + 1 });
  expect(catchUp.endCursor).toEqual({ epoch, seq: seq + 1 });
  expect(catchUp.projection).toBe("projected");
  expect(catchUp.entries[0]?.seqStart).toBe(seq);
  expect(catchUp.entries[0]?.seqEnd).toBe(seq + 1);
  expect(catchUp.entries[0]?.item).toMatchObject({ type: "assistant_message", text });
}, 30_000);

test("reconnect with no new committed rows resumes from future live provisional updates only", async () => {
  const { epoch, seq } = await writePartAndDisconnect();

  const { client, messages } = await connect();
  await client.fetchAgents({ subscribe: {} });
  expect(assistantText(messages)).toBe("");

  const catchUp = await client.fetchAgentTimeline(agentId, {
    direction: "after",
    cursor: { epoch, seq },
    limit: 0,
    projection: "canonical",
  });
  expect(catchUp.epoch).toBe(epoch);
  expect(catchUp.reset).toBe(false);
  expect(catchUp.staleCursor).toBe(false);
  expect(catchUp.gap).toBe(false);
  expect(catchUp.entries).toHaveLength(0);
  expect(catchUp.startCursor).toBeNull();
  expect(catchUp.endCursor).toBeNull();

  ctx.daemon.codex.say("fresh live after reconnect");
  await expect.poll(() => assistantText(messages), { timeout: 5_000 }).toBe("fresh live after reconnect");
}, 30_000);
