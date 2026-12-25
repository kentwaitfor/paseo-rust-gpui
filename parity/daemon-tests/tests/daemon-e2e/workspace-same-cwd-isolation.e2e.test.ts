// From Paseo 0.22.4, packages/server/src/server/workspace-same-cwd-isolation.e2e.test.ts. Only the setup was changed: the
// daemon is a program of its own, and the saved files are written as they are. "local workspace auto-title does not
// broadcast provider snapshot warm-up to clients" is missing, because its 18 providers run inside the original.
// "daemon bootstrap migrates cwd-only legacy agents before same-cwd workspaces are added" is missing too: it expects a saved
// agent to count as running, but Paseo's own program sets such an agent to closed when it starts.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, test } from "vitest";

import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

const WORKSPACE_A = "wks_same_cwd_a";
const WORKSPACE_B = "wks_same_cwd_b";
const PERMISSION_WAIT_MS = 15_000;
const CODEX = { provider: "codex", modeId: "auto" };

function savedProject(projectId: string, cwd: string) {
  const at = "2026-03-01T00:00:00.000Z";
  const displayName = path.basename(cwd);
  return { projectId, rootPath: cwd, kind: "non_git", displayName, createdAt: at, updatedAt: at, archivedAt: null };
}

function savedWorkspace(workspaceId: string, projectId: string, cwd: string, displayName: string, at: string) {
  return { workspaceId, projectId, cwd, kind: "directory", displayName, createdAt: at, updatedAt: at, archivedAt: null };
}

// Seed two active workspaces that share one cwd, so we can prove agent
// ownership and status stay workspaceId-scoped — a sibling that owns nothing
// active stays done. Both registry files must exist on disk before the daemon starts:
// bootstrapWorkspaceRegistries skips materialization when both files are
// present, leaving these seeded records untouched.
function seedSameCwdWorkspaces(): { paseoHomeRoot: string; cwd: string } {
  const paseoHomeRoot = realpathSync(mkdtempSync(path.join(tmpdir(), "paseo-same-cwd-home-")));
  const cwd = realpathSync(mkdtempSync(path.join(tmpdir(), "paseo-same-cwd-dir-")));
  const projectsDir = path.join(paseoHomeRoot, ".paseo", "projects");
  mkdirSync(projectsDir, { recursive: true });

  const project = savedProject("prj_same_cwd", cwd);
  const workspaceA = savedWorkspace(WORKSPACE_A, project.projectId, cwd, "workspace-a", "2026-03-01T00:00:00.000Z");
  // Created later so the deterministic-oldest cwd fallback would never pick B:
  // any correct attribution to B must follow the stamped workspaceId.
  const workspaceB = savedWorkspace(WORKSPACE_B, project.projectId, cwd, "workspace-b", "2026-03-02T00:00:00.000Z");

  writeFileSync(path.join(projectsDir, "projects.json"), JSON.stringify([project]));
  writeFileSync(
    path.join(projectsDir, "workspaces.json"),
    JSON.stringify([workspaceA, workspaceB]),
  );

  return { paseoHomeRoot, cwd };
}

async function statusByWorkspaceId(client: DaemonClient): Promise<Map<string, string>> {
  const workspaces = await client.fetchWorkspaces();
  return new Map(workspaces.entries.map((entry) => [entry.id, entry.status]));
}

async function workspaceName(client: DaemonClient, workspaceId: string): Promise<string | null> {
  const workspaces = await client.fetchWorkspaces();
  return workspaces.entries.find((entry) => entry.id === workspaceId)?.name ?? null;
}

async function waitForPermission(client: DaemonClient, agentId: string) {
  const parked = await client.waitForFinish(agentId, PERMISSION_WAIT_MS);
  expect(parked.status).toBe("permission");
  return parked;
}

test("workspace.create directory source with firstAgentContext generates a daemon-visible workspace title", async () => {
  const cwd = realpathSync(mkdtempSync(path.join(tmpdir(), "paseo-named-local-dir-")));
  const daemon = await TestDaemon.start();
  const client = new DaemonClient({
    url: `ws://127.0.0.1:${daemon.port}/ws`,
    appVersion: "0.1.82",
  });

  try {
    await client.connect();
    await client.patchDaemonConfig({
      metadataGeneration: { providers: [{ provider: "mock", model: "ten-second-stream" }] },
    });

    const created = await client.createWorkspace({
      source: { kind: "directory", path: cwd },
      firstAgentContext: {
        prompt: "Fix login bug",
        attachments: [],
      },
    });
    const workspaceId = created.workspace?.id;
    if (!workspaceId) {
      throw new Error(created.error ?? "Expected workspace to be created");
    }

    await expect
      .poll(() => workspaceName(client, workspaceId), { timeout: 10_000 })
      .toBe("Fix login bug");
  } finally {
    await client.close().catch(() => undefined);
    await daemon.close();
    rmSync(cwd, { recursive: true, force: true });
  }
}, 20_000);

test("create_agent_request with workspaceId does not retitle an existing workspace", async () => {
  const cwd = realpathSync(mkdtempSync(path.join(tmpdir(), "paseo-agent-submit-title-")));
  const daemon = await TestDaemon.start();
  const client = new DaemonClient({
    url: `ws://127.0.0.1:${daemon.port}/ws`,
    appVersion: "0.1.82",
  });

  try {
    await client.connect();
    await client.patchDaemonConfig({
      metadataGeneration: { providers: [{ provider: "mock", model: "ten-second-stream" }] },
    });

    const created = await client.createWorkspace({
      source: { kind: "directory", path: cwd },
    });
    const workspaceId = created.workspace?.id;
    if (!workspaceId) {
      throw new Error(created.error ?? "Expected workspace to be created");
    }
    const originalName = await workspaceName(client, workspaceId);
    expect(originalName).toBe(path.basename(cwd));

    const agent = await client.createAgent({
      provider: "mock",
      cwd,
      workspaceId,
      model: "ten-second-stream",
      initialPrompt: "Fix login bug",
    });
    expect(agent.workspaceId).toBe(workspaceId);

    expect(await workspaceName(client, workspaceId)).toBe(originalName);
  } finally {
    await client.close().catch(() => undefined);
    await daemon.close();
    rmSync(cwd, { recursive: true, force: true });
  }
}, 20_000);

test("creating another same-cwd local workspace keeps running status on the owning workspace only", async () => {
  const cwd = realpathSync(mkdtempSync(path.join(tmpdir(), "paseo-running-same-cwd-create-")));
  const daemon = await TestDaemon.start();
  const client = new DaemonClient({
    url: `ws://127.0.0.1:${daemon.port}/ws`,
    appVersion: "0.1.82",
  });

  try {
    await client.connect();

    const first = await client.createWorkspace({
      source: { kind: "directory", path: cwd },
      title: "First same-cwd workspace",
    });
    const firstWorkspaceId = first.workspace?.id;
    if (!firstWorkspaceId) {
      throw new Error(first.error ?? "Expected first workspace to be created");
    }

    const second = await client.createWorkspace({
      source: { kind: "directory", path: cwd },
      title: "Second same-cwd workspace",
    });
    const secondWorkspaceId = second.workspace?.id;
    if (!secondWorkspaceId) {
      throw new Error(second.error ?? "Expected second workspace to be created");
    }

    const agent = await client.createAgent({
      provider: "mock",
      cwd,
      workspaceId: firstWorkspaceId,
      model: "five-minute-stream",
      initialPrompt: "stay running",
    });
    expect(agent.workspaceId).toBe(firstWorkspaceId);

    await client.waitForAgentUpsert(agent.id, (snapshot) => snapshot.status === "running", 15_000);

    // Only the workspace that owns the agent is running. The same-cwd sibling
    // owns nothing active and stays done — status never fans out across a cwd.
    expect(await statusByWorkspaceId(client)).toEqual(
      new Map([
        [firstWorkspaceId, "running"],
        [secondWorkspaceId, "done"],
      ]),
    );

    const third = await client.createWorkspace({
      source: { kind: "directory", path: cwd },
      title: "Third same-cwd workspace",
    });
    const thirdWorkspaceId = third.workspace?.id;
    if (!thirdWorkspaceId) {
      throw new Error(third.error ?? "Expected third workspace to be created");
    }

    expect((await client.fetchAgent({ agentId: agent.id }))?.agent.status).toBe("running");
    expect(await statusByWorkspaceId(client)).toEqual(
      new Map([
        [firstWorkspaceId, "running"],
        [secondWorkspaceId, "done"],
        [thirdWorkspaceId, "done"],
      ]),
    );
  } finally {
    await client.close().catch(() => undefined);
    await daemon.close();
    rmSync(cwd, { recursive: true, force: true });
  }
}, 30_000);

test("two workspaces sharing one cwd compute agent status per workspaceId", async () => {
  const { paseoHomeRoot, cwd } = seedSameCwdWorkspaces();
  const daemon = await TestDaemon.start({ paseoHomeRoot });
  const client = new DaemonClient({
    url: `ws://127.0.0.1:${daemon.port}/ws`,
    appVersion: "0.1.82",
  });

  try {
    await client.connect();

    // Both seeded workspaces are visible and start with no contributing agents.
    expect(await statusByWorkspaceId(client)).toEqual(
      new Map([
        [WORKSPACE_A, "done"],
        [WORKSPACE_B, "done"],
      ]),
    );

    // 1. Agent created in workspace A carries workspaceId A. Ask mode + a
    //    write parks the agent on a pending permission, which drives the
    //    "needs_input" signal onto workspace A only — its same-cwd sibling B
    //    owns nothing and stays done.
    const agentA = await client.createAgent({
      ...CODEX,
      cwd,
      workspaceId: WORKSPACE_A,
      title: "Workspace A agent",
    });
    expect(agentA.workspaceId).toBe(WORKSPACE_A);

    await client.sendMessage(
      agentA.id,
      'Use your shell tool to run: `printf "ok" > a.txt`. Request permission and wait.',
    );
    await waitForPermission(client, agentA.id);

    const fetchedA = await client.fetchAgent({ agentId: agentA.id });
    expect(fetchedA?.agent.workspaceId).toBe(WORKSPACE_A);

    expect(await statusByWorkspaceId(client)).toEqual(
      new Map([
        [WORKSPACE_A, "needs_input"],
        [WORKSPACE_B, "done"],
      ]),
    );

    // 2. Terminal created in A is visible in A's list, but never in B's —
    //    exercises the workspaceId terminal filter at the daemon boundary.
    const createdTerminal = await client.createTerminal(cwd, "A terminal", undefined, {
      workspaceId: WORKSPACE_A,
    });
    expect(createdTerminal.terminal?.workspaceId).toBe(WORKSPACE_A);
    const terminalId = createdTerminal.terminal?.id;
    if (!terminalId) {
      throw new Error("Expected a created terminal id");
    }

    const listForA = await client.listTerminals(cwd, undefined, { workspaceId: WORKSPACE_A });
    expect(listForA.terminals.some((terminal) => terminal.id === terminalId)).toBe(true);

    const listForB = await client.listTerminals(cwd, undefined, { workspaceId: WORKSPACE_B });
    expect(listForB.terminals.some((terminal) => terminal.id === terminalId)).toBe(false);

    // 3. Agent created in workspace B carries workspaceId B and parks too. Now
    //    each workspace owns its own parked agent, so both read needs_input —
    //    by per-id ownership, not by sharing a cwd.
    const agentB = await client.createAgent({
      ...CODEX,
      cwd,
      workspaceId: WORKSPACE_B,
      title: "Workspace B agent",
    });
    expect(agentB.workspaceId).toBe(WORKSPACE_B);

    await client.sendMessage(
      agentB.id,
      'Use your shell tool to run: `printf "ok" > b.txt`. Request permission and wait.',
    );
    await waitForPermission(client, agentB.id);

    const fetchedB = await client.fetchAgent({ agentId: agentB.id });
    expect(fetchedB?.agent.workspaceId).toBe(WORKSPACE_B);

    expect(await statusByWorkspaceId(client)).toEqual(
      new Map([
        [WORKSPACE_A, "needs_input"],
        [WORKSPACE_B, "needs_input"],
      ]),
    );

    await client.killTerminal(terminalId);
  } finally {
    await client.close().catch(() => undefined);
    await daemon.close();
    rmSync(cwd, { recursive: true, force: true });
  }
}, 180000);
