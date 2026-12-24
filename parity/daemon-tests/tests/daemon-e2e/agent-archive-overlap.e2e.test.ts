// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/agent-archive-overlap.e2e.test.ts.
// The archive is held where the daemon tells Codex to archive the conversation, right after it closed the agent. Two of
// Paseo's four cases are left out, because nothing outside the daemon can cause them: a close without an archive, and a
// child agent that fails to close.
import { expect, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

test.each([
  { name: "another archive", running: false },
  { name: "an archive of a running agent", running: true },
])("an archive overlapping $name reports the outcome to both callers", async ({ running }) => {
  const daemon = await TestDaemon.start();
  const { codex } = daemon;
  const clients = [new DaemonClient({ url: daemon.url }), new DaemonClient({ url: daemon.url })];
  const [first, second] = clients;
  try {
    await Promise.all(clients.map((client) => client.connect()));
    const agent = await first.createAgent({ config: { provider: "codex", cwd: daemon.workDir } });
    // Codex has nothing to archive before the first turn.
    await first.sendMessage(agent.id, "Say hello");
    expect((await first.waitForFinish(agent.id, 10_000)).status).toBe("idle");
    if (running) {
      await first.sendMessage(agent.id, "HOLD_CHILD");
      await codex.arrived("turn/start", 2);
    }
    codex.hold("thread/archive");
    const earlier = first.archiveAgent(agent.id);
    await codex.arrived("thread/archive");
    const later = second.archiveAgent(agent.id);
    // Dispatch a subsequent RPC on the same connection before releasing provider close.
    await second.fetchAgents();
    codex.release("thread/archive");
    const [previous, archive] = await Promise.all([earlier, later]);
    const stored = await second.fetchAgent({ agentId: agent.id });
    expect(archive).toEqual({ archivedAt: expect.any(String) });
    expect(archive).toEqual({ archivedAt: stored?.agent.archivedAt });
    expect(previous).toEqual(archive);
    expect(codex.requests("turn/interrupt")).toHaveLength(running ? 1 : 0);
    expect(codex.closedSessions()).toBe(1);
    expect(codex.requests("thread/archive")).toHaveLength(1);
  } finally {
    codex.release("thread/archive");
    await Promise.all(clients.map((client) => client.close()));
    await daemon.close();
  }
});
