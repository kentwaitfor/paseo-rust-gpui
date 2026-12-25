// In place of Paseo 0.22.4, packages/server/src/server/workspace-create-git-fanout.local.e2e.test.ts, written anew.
// That one counts Git commands with the classes of the daemon in its own process. Here a stand-in for `git` writes down
// each command and its folder, so that any daemon can be asked the same. These things differ for that reason:
// - The exact number and kind of commands is a matter of the program. What is kept is which worktrees are asked about,
//   and when none is.
// - The new remote is another repository, which is empty. The daemon fetches from it by itself.
// - The client looks at each worktree, because Paseo 0.22.4 follows only those. The original test is older than that.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { WorkspaceDescriptorPayload } from "@getpaseo/protocol/messages";
import { afterEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";
import { git, gitCallsDuring, gitFolders, gitIsQuiet, gitOperation } from "../support/git-work.ts";
import { saveSiblingWorktrees } from "../support/sibling-worktrees.ts";

const ADMITTED_WITHIN_MS = 30_000;

let ctx: DaemonTestContext | null = null;
let root: string | null = null;

afterEach(async () => {
  await ctx?.cleanup();
  ctx = null;
  if (root) rmSync(root, { recursive: true, force: true });
  root = null;
});

interface Fixture {
  daemon: DaemonTestContext["daemon"];
  client: DaemonTestContext["client"];
  repoRoot: string;
  projectId: string;
  siblings: string[];
}

/** A daemon whose saved workspaces are worktrees of one repository. */
async function startFixture(siblingCount: number): Promise<Fixture> {
  root = realpathSync(mkdtempSync(join(tmpdir(), "paseo-workspace-create-fanout-")));
  const repoRoot = join(root, "repo");
  mkdirSync(repoRoot);
  git(repoRoot, ["init", "-b", "main"]);
  git(repoRoot, ["config", "user.email", "repro@example.com"]);
  git(repoRoot, ["config", "user.name", "Repro"]);
  writeFileSync(join(repoRoot, "README.md"), "repro\n");
  git(repoRoot, ["add", "README.md"]);
  git(repoRoot, ["commit", "-m", "initial"]);
  const paseoHomeRoot = join(root, "home");
  const { projectId, siblings } = saveSiblingWorktrees(repoRoot, join(root, "siblings"), paseoHomeRoot, siblingCount);
  ctx = await createDaemonTestContext({
    paseoHomeRoot,
    mcpEnabled: false,
    logsGit: true,
    env: { PASEO_GIT_MAX_PROCESSES_PER_SECOND: "64" },
  });
  return { daemon: ctx.daemon, client: ctx.client, repoRoot, projectId, siblings };
}

/** The same, and a client looks at each worktree. */
async function startObservedFixture(siblingCount: number): Promise<Fixture> {
  const fixture = await startFixture(siblingCount);
  await fixture.client.fetchWorkspaces({ page: { limit: 200 }, subscribe: {} });
  for (const cwd of fixture.siblings) await fixture.client.getCheckoutStatus(cwd);
  await gitIsQuiet(fixture.daemon);
  return fixture;
}

test("quiet observed workspaces spawn no git commands beyond the old self-heal interval", async () => {
  const { daemon } = await startObservedFixture(2);
  expect(await gitCallsDuring(daemon, () => delay(61_000))).toEqual([]);
}, 120_000);

interface GitRuntimeExpectation {
  currentBranch?: string;
  remoteUrl?: string;
  isDirty?: boolean;
  additions?: number;
  deletions?: number;
  ahead?: number;
  aheadOfOrigin?: number;
  behindOfOrigin?: number;
}

function matchesGitRuntime(workspace: WorkspaceDescriptorPayload, expected: GitRuntimeExpectation): boolean {
  const actual: Record<keyof GitRuntimeExpectation, unknown> = {
    currentBranch: workspace.gitRuntime?.currentBranch,
    remoteUrl: workspace.gitRuntime?.remoteUrl,
    isDirty: workspace.gitRuntime?.isDirty,
    additions: workspace.diffStat?.additions,
    deletions: workspace.diffStat?.deletions,
    ahead: workspace.gitRuntime?.aheadBehind?.ahead,
    aheadOfOrigin: workspace.gitRuntime?.aheadOfOrigin,
    behindOfOrigin: workspace.gitRuntime?.behindOfOrigin,
  };
  return (Object.entries(expected) as [keyof GitRuntimeExpectation, unknown][]).every(
    ([key, value]) => actual[key] === value,
  );
}

/** Resolves when the client is told this about a workspace. */
function waitForWorkspaceGitRuntime(
  { client }: Fixture,
  workspaceId: string,
  expected: GitRuntimeExpectation,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      unsubscribe();
      reject(new Error(`Timed out waiting for ${JSON.stringify(expected)} of ${workspaceId}`));
    }, 15_000);
    const unsubscribe = client.subscribe((event) => {
      if (event.type !== "workspace_update" || event.payload.kind !== "upsert") return;
      const workspace = event.payload.workspace;
      if (workspace.id !== workspaceId || !matchesGitRuntime(workspace, expected)) return;
      clearTimeout(timeout);
      unsubscribe();
      resolve();
    });
  });
}

test.each([1, 2, 10])(
  "coalesces working-file and index events for one of %i observed sibling worktrees",
  async (siblingCount) => {
    const fixture = await startObservedFixture(siblingCount);
    const changed = fixture.siblings[0]!;
    const calls = await gitCallsDuring(fixture.daemon, async () => {
      const dirty = { isDirty: true, additions: 1, deletions: 1 };
      const dirtyUpdate = waitForWorkspaceGitRuntime(fixture, "ws-sibling-0", dirty);
      writeFileSync(join(changed, "README.md"), "staged change\n");
      git(changed, ["add", "README.md"]);
      await dirtyUpdate;
    });
    // Both events lead to one look at the worktree.
    expect(calls.filter((call) => gitOperation(call) === "status")).toHaveLength(1);
    expect(gitFolders(calls)).toEqual(new Set([changed]));
  },
  120_000,
);

test.each([false, true])(
  "asks only about the worktree whose index was written anew, with base diff subscribed: %s",
  async (hasBaseDiffSubscription) => {
    const { client, daemon, siblings } = await startObservedFixture(2);
    const changed = siblings[0]!;
    if (hasBaseDiffSubscription) {
      await client.observeCheckoutDiff(changed, { mode: "base", baseRef: "main" }).ready;
      await gitIsQuiet(daemon);
    }
    const calls = await gitCallsDuring(daemon, () => git(changed, ["update-index", "--index-version=4"]));
    expect(calls.filter((call) => gitOperation(call) === "status")).toHaveLength(1);
    expect(gitFolders(calls)).toEqual(new Set([changed]));
  },
  120_000,
);

test.each([1, 2, 10])(
  "creating a workspace asks about none of its %i warm siblings",
  async (siblingCount) => {
    const { client, daemon, repoRoot, projectId, siblings } = await startObservedFixture(siblingCount);
    const calls = await gitCallsDuring(daemon, async () => {
      const response = await client.createWorkspace(newWorktree(repoRoot, projectId, "created-during-measurement"));
      expect(response.workspace?.name).toBe("created-during-measurement");
    });
    expect(calls).not.toEqual([]);
    const folders = gitFolders(calls);
    expect(siblings.filter((cwd) => folders.has(cwd))).toEqual([]);
  },
  120_000,
);

function newWorktree(cwd: string, projectId: string, name: string) {
  return {
    source: {
      kind: "worktree",
      cwd,
      projectId,
      action: "branch-off",
      refName: "main",
      branchName: name,
      worktreeSlug: name,
    },
  } as const;
}

test("refreshes every workspace that depends on a changed shared base ref", async () => {
  const { client, daemon, repoRoot, siblings } = await startObservedFixture(2);
  const changed = siblings[0]!;
  writeFileSync(join(changed, "README.md"), "branch change\n");
  git(changed, ["add", "README.md"]);
  git(changed, ["commit", "-m", "branch change"]);
  await gitIsQuiet(daemon);

  const subscription = client.observeCheckoutDiff(changed, { mode: "base", baseRef: "main" });
  const initial = await subscription.ready;
  expect(initial.files.map((file) => file.path)).toEqual(["README.md"]);
  let shown = initial.files;
  subscription.subscribe({
    snapshot: (snapshot) => {
      shown = snapshot.files;
    },
    update: (message) => {
      if (message.type === "checkout_diff_update") shown = message.payload.files;
    },
  });
  await gitIsQuiet(daemon);

  const head = git(changed, ["rev-parse", "HEAD"]);
  const calls = await gitCallsDuring(daemon, async () => {
    git(repoRoot, ["update-ref", "refs/heads/main", head]);
    await expect.poll(() => shown, { timeout: 15_000 }).toEqual([]);
  });
  expect(siblings.filter((cwd) => !gitFolders(calls).has(cwd))).toEqual([]);
  await subscription.release();
}, 120_000);

test("follows only the metadata of a repository that says something about a worktree", async () => {
  const fixture = await startObservedFixture(2);
  const { daemon, repoRoot } = fixture;
  const [first, second] = fixture.siblings as [string, string];
  const external = join(repoRoot, "..", "external-worktree");
  const during = (operation: () => unknown) => gitCallsDuring(daemon, operation);
  const told = (expected: GitRuntimeExpectation, id = "ws-sibling-0") =>
    waitForWorkspaceGitRuntime(fixture, id, expected);

  const gitDir = git(first, ["rev-parse", "--absolute-git-dir"]);
  const privateNoise = await during(() => writeFileSync(join(gitDir, "COMMIT_EDITMSG"), "ignored message\n"));
  expect(privateNoise).toEqual([]);
  const unrelatedWorktree = await during(() =>
    git(repoRoot, ["worktree", "add", "-b", "external-worktree", external, "main"]),
  );
  expect(unrelatedWorktree).toEqual([]);

  writeFileSync(join(first, "README.md"), "committed change\n");
  git(first, ["add", "README.md"]);
  await gitIsQuiet(daemon);
  const ownCommit = await during(async () => {
    const update = told({ ahead: 1 });
    git(first, ["commit", "-m", "measured commit"]);
    await update;
  });
  expect(gitFolders(ownCommit)).toEqual(new Set([first]));

  git(first, ["branch", "measured-switch", "main"]);
  await gitIsQuiet(daemon);
  const ownBranchSwitch = await during(async () => {
    const update = told({ currentBranch: "measured-switch", ahead: 0 });
    git(first, ["switch", "measured-switch"]);
    await update;
  });
  expect(gitFolders(ownBranchSwitch)).toEqual(new Set([first]));

  // It has no branches. The daemon itself fetches from it, and would bring the ones that this test makes later.
  const origin = join(repoRoot, "..", "origin.git");
  git(repoRoot, ["init", "--quiet", "--bare", origin]);
  const sharedConfig = await during(async () => {
    const updates = [told({ remoteUrl: origin }), told({ remoteUrl: origin }, "ws-sibling-1")];
    git(repoRoot, ["remote", "add", "origin", origin]);
    await Promise.all(updates);
  });
  expect(gitFolders(sharedConfig)).toEqual(new Set([first, second]));

  git(repoRoot, ["config", "branch.measured-switch.remote", "origin"]);
  git(repoRoot, ["config", "branch.measured-switch.merge", "refs/heads/measured-switch"]);
  await gitIsQuiet(daemon);
  const remoteTrackingRef = await during(async () => {
    const update = told({ aheadOfOrigin: 0, behindOfOrigin: 0 });
    git(repoRoot, ["update-ref", "refs/remotes/origin/measured-switch", git(first, ["rev-parse", "HEAD"])]);
    await update;
  });
  expect(gitFolders(remoteTrackingRef)).toEqual(new Set([first]));

  writeFileSync(join(external, "README.md"), "local upstream change\n");
  git(external, ["add", "README.md"]);
  git(external, ["commit", "-m", "local upstream change"]);
  git(repoRoot, ["branch", "local-upstream", "measured-switch"]);
  git(repoRoot, ["config", "branch.measured-switch.remote", "."]);
  git(repoRoot, ["config", "branch.measured-switch.merge", "refs/heads/local-upstream"]);
  await gitIsQuiet(daemon);
  const localUpstreamRef = await during(async () => {
    const update = told({ aheadOfOrigin: 0, behindOfOrigin: 1 });
    git(repoRoot, ["update-ref", "refs/heads/local-upstream", git(external, ["rev-parse", "HEAD"])]);
    await update;
  });
  expect(gitFolders(localUpstreamRef)).toEqual(new Set([first]));

  // This says nothing new. A daemon may look again, but only at the worktrees that somebody looks at.
  const packedRefs = await during(() => git(repoRoot, ["pack-refs", "--all", "--prune"]));
  expect([...gitFolders(packedRefs)].filter((cwd) => cwd !== first && cwd !== second)).toEqual([]);
}, 120_000);

describe("while sibling observations hydrate", () => {
  /** In how many of them the daemon has not looked for changes yet. */
  const waiting = ({ daemon, siblings }: Fixture) => {
    const folders = gitFolders(daemon.gitCalls().filter((call) => gitOperation(call) === "status"));
    return siblings.filter((cwd) => !folders.has(cwd)).length;
  };

  test("workspace archive is admitted with 52 of them", async () => {
    const fixture = await startFixture(52);
    const { client, repoRoot, projectId } = fixture;
    const created = await client.createWorkspace(newWorktree(repoRoot, projectId, "archive-during-hydration"));
    const workspaceId = created.workspace?.id;
    expect(workspaceId).toBeTypeOf("string");

    await client.fetchWorkspaces({ page: { limit: 200 }, subscribe: {} });
    expect(waiting(fixture)).toBeGreaterThan(0);
    const startedAt = Date.now();
    const archived = await client.archiveWorkspace(workspaceId ?? "");
    expect(archived.error).toBeNull();
    expect(archived.archivedAt).not.toBeNull();
    expect(Date.now() - startedAt).toBeLessThan(ADMITTED_WITHIN_MS);
  }, 180_000);

  test("workspace create is admitted with 100 of them", async () => {
    const fixture = await startFixture(100);
    const { client, repoRoot, projectId } = fixture;
    const snapshot = await client.fetchWorkspaces({ page: { limit: 200 }, subscribe: {} });
    expect(snapshot.entries).toHaveLength(100);
    expect(waiting(fixture)).toBeGreaterThan(0);
    const startedAt = Date.now();
    const response = await client.createWorkspace(newWorktree(repoRoot, projectId, "created-during-repro"));
    expect(response.error).toBeNull();
    expect(response.workspace?.name).toBe("created-during-repro");
    expect(Date.now() - startedAt).toBeLessThan(ADMITTED_WITHIN_MS);
  }, 180_000);
});
