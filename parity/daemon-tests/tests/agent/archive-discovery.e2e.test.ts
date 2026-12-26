// From Paseo 0.22.4, packages/server/src/server/agent/archive-discovery.e2e.test.ts. Only the setup was changed.
import { expect, test } from "vitest";
import { type Fields, owner } from "../../support/agent-tools.ts";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

test.each(["codex", "claude"] as const)(
  "archived %s history remains archived across MCP discovery",
  async (provider) => {
    const { client, daemon, cleanup } = await createDaemonTestContext({ claude: true });
    const cwd = daemon.workDir;
    try {
      const tools = await owner(daemon);
      const list = async (includeArchived: boolean) =>
        (await tools.use("list_agents", { cwd, includeArchived })).agents as Fields[];
      const status = async (agentId: string) =>
        (await tools.use("get_agent_status", { agentId })).snapshot as Fields;
      const agent = await client.createAgent({
        provider,
        cwd,
        modeId: provider === "codex" ? "full-access" : "bypassPermissions",
      });
      await client.sendMessage(agent.id, "Reply with ARCHIVE_OK. Do not use tools.");
      expect((await client.waitForFinish(agent.id, 30_000)).status).toBe("idle");
      expect((await list(false)).map((item) => item.agentId)).toContain(agent.id);
      await tools.use("archive_agent", { agentId: agent.id });
      const archivedAt = (await status(agent.id)).archivedAt;
      expect(archivedAt).toEqual(expect.any(String));
      expect((await list(false)).map((item) => item.agentId)).not.toContain(agent.id);

      const timeline = await client.fetchAgentTimeline(agent.id, { direction: "tail", limit: 0 });
      expect(timeline.entries.length).toBeGreaterThan(0);
      expect.soft((await status(agent.id)).archivedAt).toBe(archivedAt);
      expect.soft((await list(false)).map((item) => item.agentId)).not.toContain(agent.id);
      expect
        .soft((await list(true)).find((item) => item.agentId === agent.id)?.archivedAt)
        .toBe(archivedAt);
      const ordinary = await client.fetchAgents({ filter: { includeArchived: false } });
      expect.soft(ordinary.entries.map((entry) => entry.agent.id)).not.toContain(agent.id);
      const inclusive = await client.fetchAgents({ filter: { includeArchived: true } });
      expect
        .soft(inclusive.entries.find((entry) => entry.agent.id === agent.id)?.agent.archivedAt)
        .toBe(archivedAt);

      await client.refreshAgent(agent.id);
      expect((await status(agent.id)).archivedAt).toBeNull();
      expect((await list(false)).map((item) => item.agentId)).toContain(agent.id);
    } finally {
      await cleanup();
    }
  },
  120_000,
);
