import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

// Paseo's own test of undoing an archive makes worktrees. These use plain folders, except for the one with a slow teardown.

let ctx: DaemonTestContext;
let root: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "archived-workspaces-")));
  ctx = await createDaemonTestContext({ paseoHomeRoot: path.join(root, "home") });
});

afterEach(async () => {
  await ctx?.cleanup();
  rmSync(root, { recursive: true, force: true });
});

async function workspaceWithAgent(name: string) {
  const directory = path.join(root, name);
  mkdirSync(directory);
  const made = await ctx.client.createWorkspace({
    source: { kind: "directory", path: directory },
    title: name,
  });
  const id = made.workspace!.id;
  return { id, directory, agent: await addAgent(id, directory, `${name} agent`) };
}

async function addAgent(workspaceId: string, cwd: string, title: string) {
  return (await ctx.client.createAgent({ provider: "codex", cwd, workspaceId, title })).id;
}

const isActive = async (id: string) =>
  (await ctx.client.fetchWorkspaces()).entries.some((entry) => entry.id === id);

async function archivedAgents() {
  const { entries } = await ctx.client.fetchAgents({ filter: { includeArchived: true } });
  return entries.filter((entry) => entry.agent.archivedAt).map((entry) => entry.agent.id);
}

/** Asks for a synced copy, which the client has no method for. */
function sync(resource: "workspace" | "agent", args: object, rest: object = {}): Promise<any> {
  return (ctx.client as any).sendNamespacedCorrelatedSessionRequest({
    message: { type: `${resource}.archive.sync.request`, args, ...rest },
  });
}

test("an undo right behind an archive leaves the workspace and its agent as they were", async () => {
  const workspace = await workspaceWithAgent("one");

  const [archive] = await Promise.all([
    ctx.client.archiveWorkspace(workspace.id),
    ctx.client.undoWorkspaceArchive(workspace.id),
  ]);

  // Whether the archive was over by then depends on the machine.
  expect(archive.canceled ? archive.archivedAt : null).toBeNull();
  expect(await isActive(workspace.id)).toBe(true);
  expect(await archivedAgents()).toEqual([]);
});

test("archive, undo, archive leaves the workspace archived", async () => {
  const workspace = await workspaceWithAgent("one");

  const [, , last] = await Promise.all([
    ctx.client.archiveWorkspace(workspace.id),
    ctx.client.undoWorkspaceArchive(workspace.id),
    ctx.client.archiveWorkspace(workspace.id),
  ]);

  expect({ error: last.error, canceled: last.canceled ?? false }).toEqual({
    error: null,
    canceled: false,
  });
  expect(await isActive(workspace.id)).toBe(false);
  expect(await archivedAgents()).toEqual([workspace.agent]);
});

test("a workspace can be archived again while its undo waits for the teardown", async () => {
  const repository = path.join(root, "repository");
  const [started, go] = [path.join(root, "started"), path.join(root, "go")];
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repository, stdio: "pipe" });
  mkdirSync(repository);
  git("init", "-b", "main");
  const teardown = [`touch "${started}"; while [ ! -e "${go}" ]; do sleep 0.02; done`];
  writeFileSync(path.join(repository, "paseo.json"), JSON.stringify({ worktree: { teardown } }));
  git("add", ".");
  git("-c", "user.name=T", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false", "commit", "-m", "one");
  const made = await ctx.client.createWorkspace({
    source: { kind: "worktree", cwd: repository, worktreeSlug: "one", baseBranch: "main" },
  });
  const id = made.workspace!.id;
  const directory = made.workspace!.workspaceDirectory!;
  try {
    const first = ctx.client.archiveWorkspace(id);
    await vi.waitFor(() => expect(existsSync(started)).toBe(true), 10_000);
    const undone = ctx.client.undoWorkspaceArchive(id);

    // The app asks this before it archives.
    const inspected = await ctx.client.inspectWorkspaceArchive([id]);
    expect(inspected.results).toEqual([{ workspaceId: id, warnings: [], error: null }]);

    const last = ctx.client.archiveWorkspace(id);
    writeFileSync(go, "");
    expect((await first).canceled).toBe(true);
    await undone;
    expect((await last).error).toBeNull();
    expect(await isActive(id)).toBe(false);
    expect(existsSync(directory)).toBe(false);
  } finally {
    writeFileSync(go, "");
  }
});

test.each(["restore", "undo", "reopen", "refresh"] as const)(
  "%s after a restart returns the agents that went with the workspace, and only those",
  async (route) => {
    const workspace = await workspaceWithAgent("one");
    // An agent without a turn has no conversation that a refresh could open.
    await ctx.client.sendMessage(workspace.agent, "Say hello");
    await ctx.client.waitForFinish(workspace.agent, 10_000);
    const closed = await addAgent(workspace.id, workspace.directory, "Closed before");
    await ctx.client.archiveAgent(closed);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect((await ctx.client.archiveWorkspace(workspace.id)).error).toBeNull();
    await ctx.cleanup();
    ctx = await createDaemonTestContext({ paseoHomeRoot: path.join(root, "home") });

    expect(await ctx.client.inspectWorkspaceRecovery(workspace.id)).toMatchObject({
      kind: "recoverable",
      workspaceName: "one",
      action: "unarchive",
      branch: null,
    });
    if (route === "restore") await ctx.client.restoreWorkspace(workspace.id);
    if (route === "undo") await ctx.client.undoWorkspaceArchive(workspace.id);
    if (route === "reopen") await ctx.client.openProject(workspace.directory);
    if (route === "refresh") {
      const legacy = new DaemonClient({ url: ctx.daemon.url, appVersion: "0.1.104" });
      await legacy.connect();
      try {
        await legacy.refreshAgent(workspace.agent);
      } finally {
        await legacy.close();
      }
    }

    expect(await isActive(workspace.id)).toBe(true);
    expect(await archivedAgents()).toEqual([closed]);
  },
);

test("a workspace whose folder is gone stays archived, and the answer says why", async () => {
  const workspace = await workspaceWithAgent("one");
  const lost = { kind: "unavailable", reason: "workspace_not_archived" };
  expect(await ctx.client.inspectWorkspaceRecovery(workspace.id)).toMatchObject(lost);
  await ctx.client.archiveWorkspace(workspace.id);
  rmSync(workspace.directory, { recursive: true });

  expect(await ctx.client.inspectWorkspaceRecovery(workspace.id)).toMatchObject({
    kind: "unavailable",
    reason: "workspace_directory_missing",
  });
  await expect(ctx.client.restoreWorkspace(workspace.id)).rejects.toThrow(
    "The archived workspace directory no longer exists and cannot be recreated.",
  );
  expect(await isActive(workspace.id)).toBe(false);
  expect(existsSync(workspace.directory)).toBe(false);
  expect(await ctx.client.inspectWorkspaceRecovery("wks_unknown")).toMatchObject({
    kind: "unavailable",
    reason: "workspace_not_found",
  });
});

test("the folder that the daemon made for a workspace comes back empty", async () => {
  const client = new DaemonClient({
    url: ctx.daemon.url,
    capabilities: { [CLIENT_CAPS.projectlessWorkspaces]: true },
  });
  await client.connect();
  try {
    const made = await client.createWorkspace({ source: { kind: "managed_directory" }, title: "Alone" });
    const { id, workspaceDirectory } = made.workspace!;
    expect((await client.archiveWorkspace(id)).removedDirectory).toBe(true);
    expect(existsSync(workspaceDirectory!)).toBe(false);
    expect(await client.inspectWorkspaceRecovery(id)).toMatchObject({
      kind: "recoverable",
      action: "recreate_directory",
    });

    await client.restoreWorkspace(id);

    expect(readdirSync(workspaceDirectory!)).toEqual([]);
    const { entries } = await client.fetchWorkspaces();
    expect(entries.map((entry) => entry.id)).toContain(id);
  } finally {
    await client.close();
  }
});

test("a synced copy of the archive hears what changes, and catches up from where it was", async () => {
  const workspace = await workspaceWithAgent("one");
  const heard: any[] = [];
  ctx.client.on("workspace.archive.update" as any, (message: any) => heard.push(message.payload));
  const first = await sync("workspace", {}, { subscribe: {} });
  expect(first).toMatchObject({
    error: null,
    subscriptionId: expect.any(String),
    sync: { mode: "snapshot", reason: "no_cursor" },
    snapshot: { items: [], meta: { hasOlder: false, complete: true } },
  });

  await ctx.client.archiveWorkspace(workspace.id);
  const row = {
    workspaceId: workspace.id,
    name: "one",
    background: false,
    agents: [{ id: workspace.agent, title: "one agent", provider: "codex" }],
  };
  await expect.poll(() => heard.length).toBeGreaterThan(0);
  expect(heard[0]).toMatchObject({
    subscriptionId: first.subscriptionId,
    epoch: first.sync.epoch,
    prevSeq: first.sync.headSeq,
    event: { upserts: [{ value: row }], removals: [] },
  });

  await ctx.client.restoreWorkspace(workspace.id);
  await expect
    .poll(() => heard.at(-1).event.removals.map((removal: any) => removal.id))
    .toEqual([workspace.id]);

  const { epoch, headSeq: afterSeq } = first.sync;
  const later = await sync("workspace", {}, { sync: { epoch, afterSeq } });
  expect(later.sync).toMatchObject({ mode: "changes", epoch });
  expect(later.delta).toMatchObject({ upserts: [], removals: [{ id: workspace.id }] });
  const other = await sync("workspace", {}, { sync: { epoch: "other", afterSeq } });
  expect(other.sync).toMatchObject({ mode: "snapshot", reason: "epoch_changed" });
});

test("a synced copy of a workspace's archived agents leaves helpers out", async () => {
  const workspace = await workspaceWithAgent("one");
  await ctx.client.createAgent({
    provider: "codex",
    cwd: workspace.directory,
    workspaceId: workspace.id,
    title: "Helper",
    labels: { "paseo.parent-agent-id": workspace.agent },
  });
  const heard: any[] = [];
  ctx.client.on("agent.archive.update" as any, (message: any) => heard.push(message.payload));
  const args = { workspaceId: workspace.id };
  await sync("agent", args, { subscribe: {} });

  await ctx.client.archiveAgent(workspace.agent);

  await expect.poll(() => heard.length).toBeGreaterThan(0);
  expect(heard[0].event.upserts).toMatchObject([
    { value: { id: workspace.agent, title: "one agent", provider: "codex" } },
  ]);
  const { snapshot } = await sync("agent", args);
  expect(snapshot.items.map((item: any) => item.value.id)).toEqual([workspace.agent]);

  await ctx.client.unarchiveAgent(workspace.agent);
  await expect
    .poll(() => heard.at(-1).event.removals.map((removal: any) => removal.id))
    .toEqual([workspace.agent]);
  expect((await sync("agent", { workspaceId: "wks_unknown" })).error).toBe("Workspace not found");
});
