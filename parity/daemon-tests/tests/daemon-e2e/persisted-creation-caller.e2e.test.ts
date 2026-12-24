// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/persisted-creation-caller.e2e.test.ts.
// The setup was changed, and Paseo's look into the daemon for an open agent became a look at the agent's status.
// Agents that create others belong to phase 2 of the port, as the titles say.
import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, test } from "vitest";
import { PARENT_AGENT_ID_LABEL } from "@getpaseo/protocol/agent-labels";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

/** Whether the daemon has the agent open with its provider. */
async function isOpen({ client }: DaemonTestContext, agentId: string): Promise<boolean> {
  const status = (await client.fetchAgent({ agentId }))?.agent.status;
  return status !== undefined && status !== "closed";
}

test.each(["agent", "workspace"] as const)(
  "%s creation recognizes an unopened persisted caller after restart (phase 2)",
  async (kind) => {
        const root = await mkdtemp(path.join(tmpdir(), "persisted-caller-"));
    const cwd = path.join(root, "project");
    await mkdir(cwd);
    let ctx: DaemonTestContext | undefined;
    try {
      ctx = await createDaemonTestContext({
        paseoHomeRoot: root,
        workDir: cwd,
        mcpEnabled: false,
      });
      const parent = await ctx.client.createAgent({ provider: "codex", cwd, background: true });
      await ctx.client.sendMessage(parent.id, "Reply DONE.");
      expect((await ctx.client.waitForFinish(parent.id, 5_000)).status).toBe("idle");
      await ctx.cleanup();
      ctx = undefined;
      ctx = await createDaemonTestContext({
        paseoHomeRoot: root,
        workDir: cwd,
        mcpEnabled: false,
      });
      expect(await isOpen(ctx, parent.id)).toBe(false);
      expect(
        (await ctx.client.fetchAgents({ filter: { includeBackground: true } })).entries,
      ).toContainEqual(
        expect.objectContaining({ agent: expect.objectContaining({ id: parent.id }) }),
      );

      if (kind === "agent") {
        const child = await ctx.client.createAgent({
          provider: "codex",
          cwd,
          callerAgentId: parent.id,
        });
        expect(child.workspaceId).toBe(parent.workspaceId);
        expect(child.labels[PARENT_AGENT_ID_LABEL]).toBe(parent.id);
      } else {
        const result = await ctx.client.createWorkspace({
          source: { kind: "directory", path: cwd },
          callerAgentId: parent.id,
        });
        expect(result.error).toBeNull();
        expect(result.workspace?.background).toBe(true);
      }
      expect(await isOpen(ctx, parent.id)).toBe(false);
    } finally {
      await ctx?.cleanup();
      await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
  },
  60_000,
);

test("creation still rejects a caller removed by workspace archive (phase 2)", async () => {
  const root = await mkdtemp(path.join(tmpdir(), "archived-caller-"));
  const cwd = path.join(root, "project");
  await mkdir(cwd);
  execFileSync("git", ["init", cwd], { stdio: "pipe" });
  const ctx = await createDaemonTestContext({
    paseoHomeRoot: root,
    workDir: cwd,
    mcpEnabled: false,
  });
  try {
    const parent = await ctx.client.createAgent({ provider: "codex", cwd });
    if (!parent.workspaceId) throw new Error("Missing workspace");
    const archived = await ctx.client.archiveWorkspace(parent.workspaceId);
    expect(archived.error).toBeNull();
    expect(await isOpen(ctx, parent.id)).toBe(false);
    await expect(
      ctx.client.createAgent({ provider: "codex", cwd, callerAgentId: parent.id }),
    ).rejects.toThrow(`Caller agent ${parent.id} not found`);
  } finally {
    await ctx.cleanup();
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}, 60_000);
