// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/timeline-window.e2e.test.ts.
// The entries that Paseo adds inside the daemon are saved before it starts, or come from a turn.
import type { AgentTimelineItem } from "@getpaseo/protocol/agent-types";
import { describe, test, expect } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";
import { createContextWithTimelines } from "../../support/saved-timeline.ts";

function rows(count: number): AgentTimelineItem[] {
  return Array.from({ length: count }, (_, index) => ({ type: "user_message", text: `row ${index + 1}` }));
}

function shellCall(status: "running" | "completed", output: unknown): AgentTimelineItem {
  const detail = { type: "unknown" as const, input: { cmd: "sleep 10" }, output };
  return { type: "tool_call", callId: "call_1", name: "shell", status, error: null, detail };
}

function toolLifecycleAcrossCursor(): AgentTimelineItem[] {
  const items = [shellCall("running", null)];
  for (let seq = 2; seq <= 249; seq += 1) {
    items.push({ type: "assistant_message", text: `background ${seq}` });
  }
  return [...items, shellCall("completed", { stdout: "done" })];
}

describe("daemon E2E - timeline window", () => {
  test("canonical tail limit returns one finalized committed assistant row at the window boundary", async () => {
    const ctx = await createDaemonTestContext();
    try {
      const agent = await ctx.client.createAgent({
        provider: "codex",
        cwd: ctx.daemon.workDir,
        title: "Timeline Window Boundary Test",
        modeId: "full-access",
      });

      const expected = "READY";
      await ctx.client.sendMessage(agent.id, `Respond with exactly: ${expected}`);
      const finalState = await ctx.client.waitForFinish(agent.id, 5_000);
      expect(finalState.status).toBe("idle");

      const timeline = await ctx.client.fetchAgentTimeline(agent.id, {
        direction: "tail",
        limit: 1,
        projection: "canonical",
      });

      const assistantTexts = timeline.entries
        .flatMap(({ item }) => (item.type === "assistant_message" ? [item.text] : []));

      expect(assistantTexts).toEqual([expected]);
      expect(timeline.startCursor?.seq).toBe(timeline.endCursor?.seq);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("canonical tail limit does not widen to full history once boundary is resolved", async () => {
    const ctx = await createDaemonTestContext();
    try {
      const agent = await ctx.client.createAgent({
        provider: "codex",
        cwd: ctx.daemon.workDir,
        title: "Timeline Window Scope Test",
        modeId: "full-access",
      });

      await ctx.client.sendMessage(agent.id, "Respond with exactly: FIRST");
      expect((await ctx.client.waitForFinish(agent.id, 5_000)).status).toBe("idle");

      const expected = "SECOND";
      await ctx.client.sendMessage(agent.id, "next");
      expect((await ctx.client.waitForFinish(agent.id, 5_000)).status).toBe("idle");
      await ctx.client.sendMessage(agent.id, `Respond with exactly: ${expected}`);
      expect((await ctx.client.waitForFinish(agent.id, 5_000)).status).toBe("idle");

      const timeline = await ctx.client.fetchAgentTimeline(agent.id, {
        direction: "tail",
        limit: 1,
        projection: "canonical",
      });

      const assistantTexts = timeline.entries
        .flatMap(({ item }) => (item.type === "assistant_message" ? [item.text] : []));

      expect(assistantTexts.join("")).toBe(expected);
      expect(timeline.hasOlder).toBe(true);
      expect(timeline.startCursor?.seq).toBeGreaterThan(1);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("timeline fetch returns one projected in-progress tool call instead of lifecycle deltas", async () => {
    const ctx = await createContextWithTimelines([[
      { type: "user_message", text: "run the tool" },
      ...Array.from({ length: 120 }, (_, progress) => shellCall("running", { progress })),
    ]]);
    try {
      const [agentId] = ctx.agentIds;
      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "tail",
        limit: 100,
        projection: "projected",
      });

      const toolEntries = timeline.entries.filter((entry) => entry.item.type === "tool_call");
      expect(timeline.projection).toBe("projected");
      expect(timeline.entries.map((entry) => entry.item.type)).toEqual([
        "user_message",
        "tool_call",
      ]);
      expect(toolEntries).toHaveLength(1);
      expect(toolEntries[0]?.collapsed).toContain("tool_lifecycle");
      expect(toolEntries[0]?.sourceSeqRanges).toEqual([{ startSeq: 2, endSeq: 121 }]);
      expect(timeline.endCursor?.seq).toBe(121);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("legacy canonical requests return full projected items after the cursor", async () => {
    const ctx = await createContextWithTimelines([toolLifecycleAcrossCursor()]);
    try {
      const [agentId] = ctx.agentIds;
      const baseline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "tail",
        limit: 0,
      });
      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "after",
        cursor: { epoch: baseline.epoch, seq: 249 },
        limit: 100,
        projection: "canonical",
      });

      expect(timeline.projection).toBe("projected");
      expect(timeline.entries).toHaveLength(1);
      expect(timeline.startCursor?.seq).toBe(250);
      expect(timeline.endCursor?.seq).toBe(250);
      expect(timeline.entries[0]?.seqStart).toBe(1);
      expect(timeline.entries[0]?.seqEnd).toBe(250);
      expect(timeline.entries[0]?.sourceSeqRanges).toEqual([
        { startSeq: 1, endSeq: 1 },
        { startSeq: 250, endSeq: 250 },
      ]);
      expect(timeline.entries[0]?.item.type).toBe("tool_call");
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("projected after fetch returns the full projected tool item for a new lifecycle update", async () => {
    const ctx = await createContextWithTimelines([toolLifecycleAcrossCursor()]);
    try {
      const [agentId] = ctx.agentIds;
      const baseline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "tail",
        limit: 0,
      });
      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "after",
        cursor: { epoch: baseline.epoch, seq: 249 },
        limit: 100,
        projection: "projected",
      });

      expect(timeline.projection).toBe("projected");
      expect(timeline.entries).toHaveLength(1);
      expect(timeline.startCursor?.seq).toBe(250);
      expect(timeline.endCursor?.seq).toBe(250);
      expect(timeline.entries[0]?.seqStart).toBe(1);
      expect(timeline.entries[0]?.seqEnd).toBe(250);
      expect(timeline.entries[0]?.sourceSeqRanges).toEqual([
        { startSeq: 1, endSeq: 1 },
        { startSeq: 250, endSeq: 250 },
      ]);
      expect(timeline.entries[0]?.item.type).toBe("tool_call");
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("reset timeline fetch reports older history when the reset slice starts after window min", async () => {
    const ctx = await createContextWithTimelines([rows(600)]);
    try {
      const [agentId] = ctx.agentIds;
      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "tail",
        cursor: { epoch: "stale-epoch", seq: 600 },
        limit: 200,
      });

      expect(timeline.reset).toBe(true);
      expect(timeline.staleCursor).toBe(true);
      expect(timeline.startCursor?.seq).toBeGreaterThan(timeline.window.minSeq);
      expect(timeline.hasOlder).toBe(true);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("tail fetch does not re-fetch full plain chat history", async () => {
    const ctx = await createContextWithTimelines([rows(600)]);
    try {
      const [agentId] = ctx.agentIds;
      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "tail",
        limit: 100,
      });

      expect(timeline.entries).toHaveLength(100);
      expect(timeline.startCursor?.seq).toBe(501);
      expect(timeline.endCursor?.seq).toBe(600);
      expect(timeline.hasOlder).toBe(true);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("after fetch does not re-fetch full plain chat history", async () => {
    const ctx = await createContextWithTimelines([rows(600)]);
    try {
      const [agentId] = ctx.agentIds;
      const epoch = (
        await ctx.client.fetchAgentTimeline(agentId, {
          direction: "tail",
          limit: 1,
        })
      ).epoch;

      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "after",
        cursor: { epoch, seq: 300 },
        limit: 100,
      });

      expect(timeline.entries).toHaveLength(100);
      expect(timeline.startCursor?.seq).toBe(301);
      expect(timeline.endCursor?.seq).toBe(400);
      expect(timeline.hasNewer).toBe(true);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("projected after limit returns 100 projected entries with their canonical coverage", async () => {
    const ctx = await createContextWithTimelines([[
      ...Array.from({ length: 200 }, (): AgentTimelineItem => ({ type: "assistant_message", text: "x" })),
      ...Array.from({ length: 150 }, (_, index): AgentTimelineItem => ({
        type: "user_message",
        text: `message ${index + 1}`,
      })),
    ]]);
    try {
      const [agentId] = ctx.agentIds;
      const epoch = (
        await ctx.client.fetchAgentTimeline(agentId, {
          direction: "tail",
          limit: 1,
        })
      ).epoch;

      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "after",
        cursor: { epoch, seq: 0 },
        limit: 100,
        projection: "projected",
      });

      expect({
        entryCount: timeline.entries.length,
        firstEntry: timeline.entries[0],
        lastEntry: timeline.entries.at(-1),
        startCursor: timeline.startCursor,
        endCursor: timeline.endCursor,
        hasNewer: timeline.hasNewer,
      }).toEqual({
        entryCount: 100,
        firstEntry: {
          provider: "codex",
          item: { type: "assistant_message", text: "x".repeat(200) },
          timestamp: expect.any(String),
          seqStart: 1,
          seqEnd: 200,
          sourceSeqRanges: [{ startSeq: 1, endSeq: 200 }],
          collapsed: ["assistant_merge"],
        },
        lastEntry: {
          provider: "codex",
          item: { type: "user_message", text: "message 99" },
          timestamp: expect.any(String),
          seqStart: 299,
          seqEnd: 299,
          sourceSeqRanges: [{ startSeq: 299, endSeq: 299 }],
          collapsed: [],
        },
        startCursor: { epoch, seq: 1 },
        endCursor: { epoch, seq: 299 },
        hasNewer: true,
      });
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("projected empty after fetch preserves older history availability", async () => {
    const ctx = await createContextWithTimelines([rows(160)]);
    try {
      const [agentId] = ctx.agentIds;
      const tail = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "tail",
        limit: 100,
        projection: "projected",
      });
      expect(tail.hasOlder).toBe(true);
      expect(tail.startCursor?.seq).toBe(61);
      expect(tail.endCursor?.seq).toBe(160);

      const after = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "after",
        cursor: { epoch: tail.epoch, seq: tail.endCursor?.seq ?? 160 },
        limit: 100,
        projection: "projected",
      });

      expect(after.entries).toHaveLength(0);
      expect(after.hasOlder).toBe(true);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);

  test("before fetch does not re-fetch full plain chat history", async () => {
    const ctx = await createContextWithTimelines([rows(600)]);
    try {
      const [agentId] = ctx.agentIds;
      const epoch = (
        await ctx.client.fetchAgentTimeline(agentId, {
          direction: "tail",
          limit: 1,
        })
      ).epoch;

      const timeline = await ctx.client.fetchAgentTimeline(agentId, {
        direction: "before",
        cursor: { epoch, seq: 501 },
        limit: 100,
      });

      expect(timeline.entries).toHaveLength(100);
      expect(timeline.startCursor?.seq).toBe(401);
      expect(timeline.endCursor?.seq).toBe(500);
      expect(timeline.hasOlder).toBe(true);
    } finally {
      await ctx.cleanup();
    }
  }, 30_000);
});
