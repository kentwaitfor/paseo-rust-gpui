// Puts entries in an agent's timeline. Paseo's tests do that inside the running daemon. Here the daemon is stopped, the
// store of Paseo 0.22.4 writes them to the database, and the daemon starts again. Both daemons use the same tables.
import type { AgentTimelineItem } from "@getpaseo/protocol/agent-types";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createDaemonTestContext, type DaemonTestContext } from "./daemon-test-context.ts";
import type { TestDaemonOptions } from "./daemon-program.ts";

export interface SeededContext extends DaemonTestContext {
  /** The agents with the timelines, in the same order. */
  agentIds: string[];
}

/** A daemon with one agent of Codex for each timeline. None of them had a turn. */
export async function createContextWithTimelines(
  timelines: AgentTimelineItem[][],
  options: TestDaemonOptions = {},
): Promise<SeededContext> {
  const root = await mkdtemp(path.join(tmpdir(), "seeded-timeline-"));
  const folders = { ...options, paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
  const removeRoot = () => rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  try {
    const before = await createDaemonTestContext(folders);
    const agentIds: string[] = [];
    try {
      for (const _ of timelines) {
        const config = { provider: "codex", cwd: folders.workDir, modeId: "full-access" };
        agentIds.push((await before.client.createAgent({ config })).id);
      }
    } finally {
      await before.cleanup();
    }
    await saveTimelines(before.daemon.paseoHome, agentIds.map((id, index) => [id, timelines[index]]));
    const ctx = await createDaemonTestContext(folders);
    return {
      ...ctx,
      agentIds,
      cleanup: async () => {
        await ctx.cleanup();
        await removeRoot();
      },
    };
  } catch (error) {
    await removeRoot();
    throw error;
  }
}

interface TimelineStore {
  ingest(
    scope: { agentId: string },
    entry: { item: AgentTimelineItem; provider: string },
    options: { publish: () => void },
  ): Promise<{ kind: string }>;
}

async function saveTimelines(paseoHome: string, timelines: [string, AgentTimelineItem[]][]): Promise<void> {
  // These modules are not part of the package's public interface.
  const server = import.meta.resolve("@getpaseo/server");
  const { openDaemonDatabase } = await import(new URL("./database/index.js", server).href);
  const { createStoredAgentTimeline, timelineSchema } = await import(
    new URL("./agent/timeline/index.js", server).href
  );
  const quiet = () => {};
  const logger = { trace: quiet, debug: quiet, info: quiet, warn: console.warn, error: console.error };
  const file = path.join(paseoHome, "paseo.db");
  const database = openDaemonDatabase({ path: file, modules: [timelineSchema], logger });
  try {
    const store = createStoredAgentTimeline(database) as TimelineStore;
    for (const [agentId, items] of timelines) {
      for (const item of items) {
        const result = await store.ingest({ agentId }, { item, provider: "codex" }, { publish: quiet });
        if (result.kind === "dropped") throw new Error("The timeline did not take an entry");
      }
    }
  } finally {
    database.close();
  }
}
