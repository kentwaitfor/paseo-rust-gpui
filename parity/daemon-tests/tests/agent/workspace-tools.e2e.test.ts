// From Paseo 0.22.4, packages/server/src/server/agent/mcp-parity.e2e.test.ts and agent-mcp.e2e.test.ts, except for the
// last test. The daemon is a program here, and its agents use the stand-in for Codex.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { type Fields, owner, Tools } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const WORKER = { provider: "codex/gpt-5.4-mini", initialPrompt: "Say done." };

const str = (value: unknown) => {
  expect(value).toBeTypeOf("string");
  return value as string;
};
const list = (value: unknown) => value as Fields[];

describe("tools for workspaces", { timeout: 60_000 }, () => {
  let context: DaemonTestContext;
  let user: Tools;
  let repository: string;
  const made: string[] = [];

  beforeAll(async () => {
    context = await createDaemonTestContext();
    user = await owner(context.daemon);
  });

  afterAll(() => context.cleanup());

  beforeEach(async () => {
    repository = await realpath(await mkdtemp(path.join(os.tmpdir(), "workspace-tools-")));
    git("init", "-q", "-b", "main");
    git("config", "user.email", "test@example.com");
    git("config", "user.name", "Test User");
    await commit("README.md", "# repo\n");
  });

  afterEach(async () => {
    for (const workspaceId of made.splice(0).toReversed()) {
      await user.call("archive_workspace", { workspaceId, force: true });
    }
    await rm(repository, { recursive: true, force: true });
  });

  function git(...args: string[]) {
    execFileSync("git", args, { cwd: repository, stdio: "pipe" });
  }

  async function commit(name: string, text: string) {
    await writeFile(path.join(repository, name), text);
    git("add", name);
    git("-c", "commit.gpgsign=false", "commit", "-qm", name);
  }

  async function workspace(tools: Tools, args: Fields) {
    const created = await tools.use("create_workspace", args);
    made.push(str(created.workspaceId));
    return { ...created, workspaceId: str(created.workspaceId), cwd: str(created.cwd) };
  }

  async function worker(workspaceId: string, more: Fields = {}) {
    const { agentId } = await user.use("create_agent", { workspaceId, title: "Worker", ...WORKER, ...more });
    return { agentId: str(agentId), tools: await owner(context.daemon, str(agentId)) };
  }

  const ids = async (args: Fields = {}) => {
    const { workspaces } = await user.use("list_workspaces", args);
    return list(workspaces).map(({ workspaceId }) => workspaceId);
  };

  test.each([false, true])("archive_workspace respects force=%s for untracked files", async (force) => {
    const branchName = `parity-archive-${force}`;
    const where = { isolation: "worktree", path: repository, baseBranch: "main", branchName };
    const { workspaceId, cwd } = await workspace(user, where);
    const file = path.join(cwd, "untracked.txt");
    await writeFile(file, "keep this file");

    if (force) {
      const result = await user.use("archive_workspace", { workspaceId, force: true });
      expect(result.removedDirectory).toBe(true);
      await expect(readFile(file, "utf8")).rejects.toMatchObject({ code: "ENOENT" });
      return;
    }
    const response = await user.call("archive_workspace", { workspaceId });
    expect(response.isError).toBe(true);
    const text = response.content.map((item) => item.text).join("\n");
    expect(text).toContain("1 file has uncommitted changes that will be deleted.");
    expect(text).toContain("Nothing was changed.");
    expect(response.structuredContent).toMatchObject({ workspaceId, blocked: true, error: text });
    await expect(readFile(file, "utf8")).resolves.toBe("keep this file");
    expect(await ids()).toContain(workspaceId);
  });

  test("background worktree creation, discovery and archive use ordinary workspace ownership", async () => {
    const where = { isolation: "worktree", path: repository, baseBranch: "main", branchName: "parity-background" };
    const created = await workspace(user, { ...where, background: true });
    const { workspaceId } = created;
    expect(created).toMatchObject({ background: true });
    expect(await ids()).not.toContain(workspaceId);
    const inclusive = await user.use("list_workspaces", { includeBackground: true });
    expect(list(inclusive.workspaces)).toContainEqual(expect.objectContaining({ workspaceId, background: true }));

    const { agentId, tools } = await worker(workspaceId);
    const terminal = await tools.use("create_terminal", { name: "Background terminal" });
    expect(terminal.cwd).toBe(created.cwd);
    const status = await user.use("get_agent_status", { agentId });
    expect((status.snapshot as Fields).workspaceId).toBe(workspaceId);
    await context.client.waitForFinish(agentId, 15_000);

    const archived = await user.use("archive_workspace", { workspaceId });
    expect(archived.archivedAgentIds).toContain(agentId);
    const { terminals } = await user.use("list_terminals", { all: true });
    expect(list(terminals).map(({ id }) => id)).not.toContain(terminal.id);
    expect(await ids({ includeBackground: true })).not.toContain(workspaceId);
  });

  test("agent-scoped workspace creation inherits visibility and permits an explicit false override", async () => {
    const parent = await workspace(user, { isolation: "local", path: repository, background: true });
    const parentWorkspaceId = parent.workspaceId;
    const { agentId, tools } = await worker(parentWorkspaceId);

    const inherited = await workspace(tools, { isolation: "local" });
    expect(inherited).toMatchObject({ background: true, parentWorkspaceId });
    const visible = await workspace(tools, { isolation: "local", background: false });
    expect(visible).toMatchObject({ background: false, parentWorkspaceId });
    const branch = { isolation: "worktree", branchName: "parentage-child", baseBranch: "main" };
    const worktree = await workspace(tools, { ...branch, background: false });
    expect(worktree).toMatchObject({ parentWorkspaceId });

    const created = await context.client.createWorkspace({
      source: { kind: "directory", path: repository },
      callerAgentId: agentId,
      background: false,
    });
    const id = str(created.workspace?.id);
    made.push(id);
    expect(created.workspace?.parentWorkspaceId).toBe(parentWorkspaceId);
    const { entries } = await context.client.fetchWorkspaces();
    expect(entries).toContainEqual(expect.objectContaining({ id, parentWorkspaceId }));
  });

  test("workspace metadata create, update, delete, list, and live snapshot work end-to-end over MCP", async () => {
    const issue = (number: number) => `https://github.com/getpaseo/paseo/issues/${number}`;
    const title = "Metadata flow";
    const metadata = { issues: [issue(10)], body: "Initial body" };
    const created = await workspace(user, { isolation: "local", path: repository, title, metadata });
    const { workspaceId } = created;
    expect(created).toMatchObject({ metadata });

    const row = async () => {
      const { workspaces } = await user.use("list_workspaces");
      return list(workspaces).find((entry) => entry.workspaceId === workspaceId);
    };
    expect(await row()).toMatchObject({ name: title, hasMetadata: true });
    expect(await row()).not.toHaveProperty("metadata");
    expect(await user.use("inspect_workspace", { workspaceId })).toMatchObject({ workspaceId, title, metadata });

    // Without a workspaceId it is the caller's workspace, and null takes a field away.
    const { tools } = await worker(workspaceId);
    const patch = { issues: [issue(10), issue(20)], notes: "Added second issue" };
    const patched = await tools.use("update_workspace", { metadata: { ...patch, body: null } });
    expect(patched).toMatchObject({ workspaceId, title });
    expect(patched.metadata).toEqual(patch);
    const inspected = await tools.use("inspect_workspace");
    expect(inspected).toMatchObject({ workspaceId, title });
    expect(inspected.metadata).toEqual(patch);
    expect(await row()).toMatchObject({ hasMetadata: true });

    const { entries } = await context.client.fetchWorkspaces();
    expect(entries.find(({ id }) => id === workspaceId)?.metadata).toEqual(patch);
  });

  test("a background agent's children and workspaces are background unless it overrides", async () => {
    const background = async (id: unknown) => (await context.client.fetchAgent(str(id)))!.agent.background === true;
    const { workspaceId } = await workspace(user, { isolation: "local", path: repository });
    const caller = await worker(workspaceId, { background: true });
    expect(await background(caller.agentId)).toBe(true);
    const child = { ...WORKER, subscribe: false };
    const inherited = await caller.tools.use("create_agent", { ...child, title: "Inherited child" });
    expect(await background(inherited.agentId)).toBe(true);
    const visible = await caller.tools.use("create_agent", { ...child, title: "Visible child", background: false });
    expect(await background(visible.agentId)).toBe(false);
    expect(await workspace(caller.tools, { isolation: "local" })).toMatchObject({ background: true });
  });

  test("create_workspace with local isolation adopts only an existing directory", async () => {
    const missing = path.join(repository, "does-not-exist");
    const file = path.join(repository, "README.md");
    for (const wrong of [missing, file]) {
      const result = await user.call("create_workspace", { isolation: "local", path: wrong });
      expect(result.isError).toBe(true);
      expect(result.structuredContent).toMatchObject({ error: `Directory not found: ${wrong}` });
    }
    const { workspaceId, cwd } = await workspace(user, { isolation: "local", path: repository });
    const { workspaces } = await user.use("list_workspaces", { cwd: repository });
    expect(list(workspaces)).toEqual([expect.objectContaining({ workspaceId, cwd })]);
  });

  test("workspace creation owns async setup and terminal bootstrap before agent attachment", async () => {
    const wait = 'while [ ! -f "$PASEO_WORKTREE_PATH/allow-setup" ]; do sleep 0.05; done; ';
    const setup = [`${wait}echo "done" > "$PASEO_WORKTREE_PATH/setup-done.txt"`];
    const command = 'echo "dev-server" > dev-terminal.txt; tail -f /dev/null';
    const worktree = { setup, terminals: [{ name: "Dev Server", command }] };
    await commit("paseo.json", JSON.stringify({ worktree }));

    const where = { isolation: "worktree", path: repository, baseBranch: "main" };
    const started = performance.now();
    const { workspaceId } = await workspace(user, { ...where, worktreeSlug: "mcp-worktree-setup-test" });
    expect(performance.now() - started).toBeLessThan(2500);
    const { cwd } = await user.use("create_agent", { workspaceId, title: "Setup", ...WORKER });
    const there = (name: string) => existsSync(path.join(str(cwd), name));
    expect(cwd).toContain(`${path.sep}worktrees${path.sep}`);
    expect([there("setup-done.txt"), there("dev-terminal.txt")]).toEqual([false, false]);

    await writeFile(path.join(str(cwd), "allow-setup"), "ok\n");
    await vi.waitFor(() => expect(there("setup-done.txt")).toBe(true), 15_000);
    await vi.waitFor(() => expect(there("dev-terminal.txt")).toBe(true), 30_000);
  });

  test("list_profiles returns configured agent profiles, including notes", async () => {
    expect(await user.use("list_profiles")).toEqual({ profiles: [] });
    const profile = {
      id: "ui-profile",
      name: "UI work",
      provider: "claude",
      model: "claude-test-model",
      modeId: "bypassPermissions",
      notes: "Use for UI work: components, layout, design tokens. Not for backend.",
    };
    await context.client.patchDaemonConfig({ agentProfiles: [profile] });
    expect(await user.use("list_profiles")).toEqual({ profiles: [profile] });
  });

  // Not from Paseo.
  test("a request that does not fit says why, and changes nothing", async () => {
    const before = await ids({ includeBackground: true, limit: 100 });
    const local = { isolation: "local", path: repository };
    const worktree = { isolation: "worktree", path: repository };
    const needs = "Worktree options require isolation worktree";
    const { workspaceId } = await workspace(user, { ...local, title: "Kept" });
    const cases: [string, Fields, string, string?][] = [
      ["create_workspace", { isolation: "local" }, "cwd is required"],
      ["create_workspace", { ...local, mode: "branch-off" }, needs],
      ["create_workspace", { ...local, projectId: "prj_no" }, "Unknown project: prj_no", "unknown_project"],
      ["create_workspace", { ...local, isolation: "managed" }, "path cannot be set when isolation is managed"],
      ["create_workspace", { isolation: "managed", branch: "x" }, needs],
      ["create_workspace", { isolation: "worktree", projectId: "prj_no" }, "Project not found: prj_no"],
      ["create_workspace", { ...worktree, prNumber: 1 }, "branch, prNumber, and forge require a checkout mode"],
      ["create_workspace", { ...worktree, mode: "checkout-pr" }, "prNumber is required for checkout-pr mode"],
      [
        "create_workspace",
        { ...worktree, mode: "checkout-branch", branch: "nope" },
        "Unknown branch: nope",
        "unknown_branch",
      ],
      ["inspect_workspace", {}, "workspaceId is required outside an agent-scoped session"],
      ["inspect_workspace", { workspaceId: "wks_no" }, "Workspace wks_no not found"],
      ["update_workspace", { workspaceId }, "Specify at least one field to update: title or metadata"],
    ];
    for (const [tool, args, error, code] of cases) {
      const { structuredContent } = await user.call(tool, args);
      expect(structuredContent, JSON.stringify(args)).toEqual({
        serverId: expect.any(String),
        error,
        ...(code ? { code } : {}),
      });
    }
    const empty = await user.call("rename_workspace", { workspaceId, title: " " });
    expect(empty.content[0].text).toContain("title: title is required");
    const unknown = await user.call("archive_workspace", { workspaceId: "wks_no" });
    expect(unknown.content[0].text).toBe("Workspace not found: wks_no");
    expect(await user.use("inspect_workspace", { workspaceId })).toMatchObject({ title: "Kept" });

    expect(await user.use("rename_workspace", { workspaceId, title: " New " })).toMatchObject({ title: "New" });
    expect(await user.use("update_workspace", { workspaceId, title: null })).toMatchObject({ title: null });
    await user.use("archive_workspace", { workspaceId });
    const archived = await user.call("rename_workspace", { workspaceId, title: "x" });
    expect(archived.content[0].text).toBe(`Workspace ${workspaceId} is archived`);
    expect(await ids({ includeBackground: true, limit: 100 })).toEqual(before);
  });
});
