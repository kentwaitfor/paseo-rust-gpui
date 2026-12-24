// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/agent-unarchive.e2e.test.ts. Paseo counts the calls of its
// fake providers. Here the programs that the daemon starts are counted, and what it asks them. OpenCode is left out,
// because the tests have no stand-in for it.
import { expect, test } from "vitest";
import { isRunning } from "../../support/codex-stand-in.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

interface Counts {
  created: number;
  resumed: number;
  closed: number;
  nativelyArchived: number;
  nativelyUnarchived: number;
}

function countCodex({ codex }: TestDaemon): Counts {
  return {
    created: codex.requests("thread/start").length,
    resumed: codex.requests("thread/resume").length,
    closed: codex.closedSessions(),
    nativelyArchived: codex.requests("thread/archive").length,
    nativelyUnarchived: codex.requests("thread/unarchive").length,
  };
}

function countClaude(daemon: TestDaemon): Counts {
  const sessions = daemon.claudeSessions();
  return {
    created: sessions.filter(({ resumed }) => !resumed).length,
    resumed: sessions.filter(({ resumed }) => resumed).length,
    closed: sessions.filter(({ pid }) => !isRunning(pid)).length,
    nativelyArchived: 0,
    nativelyUnarchived: 0,
  };
}

test.each([
  { provider: "codex", nativeArchive: true, count: countCodex },
  { provider: "claude", nativeArchive: false, count: countClaude },
])(
  "unarchiveAgent restores an archived $provider agent without close/respawn/history-reload, is idempotent, and lazy-resumes",
  async ({ provider, nativeArchive, count }) => {
    const daemon = await TestDaemon.start({ claude: provider === "claude" });
    const client = new DaemonClient({ url: daemon.url });
    const observer = new DaemonClient({ url: daemon.url });
    try {
      await Promise.all([client.connect(), observer.connect()]);
      expect(client.getLastServerInfoMessage()?.features?.unarchiveAgent).toBe(true);

      // Unknown agent returns an error.
      await expect(client.unarchiveAgent("00000000-0000-4000-8000-000000000404")).rejects.toThrow(
        /unknown agent/i,
      );

      const created = await client.createAgent({ config: { provider, cwd: daemon.workDir } });

      // Idempotent on already-active agent: no close, no respawn, no native archive call.
      await client.unarchiveAgent(created.id);
      expect(count(daemon)).toMatchObject({ closed: 0, resumed: 0, nativelyUnarchived: 0 });

      // Run turn 1 so persistence handle is recorded, then archive.
      await client.sendMessage(created.id, `Respond with exactly: turn-1-${provider}`);
      expect((await client.waitForFinish(created.id, 10_000)).status).toBe("idle");
      await client.archiveAgent(created.id);
      const native = nativeArchive ? 1 : 0;
      const archived = { created: 1, resumed: 0, closed: 1, nativelyArchived: native, nativelyUnarchived: 0 };
      await expect.poll(() => count(daemon)).toEqual(archived);

      const observedUpdates: { archivedAt?: string | null; status: string }[] = [];
      await observer.fetchAgents({ subscribe: {} });
      const unsubscribe = observer.on("agent_update", ({ payload }) => {
        if (payload.kind !== "upsert" || payload.agent.id !== created.id) return;
        observedUpdates.push({ archivedAt: payload.agent.archivedAt, status: payload.agent.status });
      });

      // Lightweight unarchive: nothing is closed, resumed or created.
      await client.unarchiveAgent(created.id);
      expect(count(daemon)).toEqual({ ...archived, nativelyUnarchived: native });
      await expect
        .poll(() => observedUpdates.some((u) => u.archivedAt === null && u.status === "closed"))
        .toBe(true);
      unsubscribe();

      // Idempotent when called again on now-active closed agent.
      await client.unarchiveAgent(created.id);
      expect(count(daemon)).toEqual({ ...archived, nativelyUnarchived: native });

      // Follow-up prompt cleanly lazy-resumes without refresh_agent_request.
      await client.sendMessage(created.id, `Respond with exactly: turn-2-${provider}`);
      const second = await client.waitForFinish(created.id, 10_000);
      expect(second.status).toBe("idle");
      expect(second.lastMessage).toBe(`turn-2-${provider}`);
      expect(count(daemon).resumed).toBe(1);
      if (provider === "codex") expect(daemon.codex.prompts()).toHaveLength(2);
    } finally {
      await Promise.all([client.close(), observer.close()]);
      await daemon.close();
    }
  },
  30_000,
);
