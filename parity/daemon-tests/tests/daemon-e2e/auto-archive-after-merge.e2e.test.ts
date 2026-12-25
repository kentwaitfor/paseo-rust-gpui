// The first test takes the place of Paseo 0.22.4, packages/server/src/server/daemon-e2e/
// auto-archive-unrelated-github-merge.real.e2e.test.ts, which needs an account on GitHub. Here a stand-in for `gh` says
// what became of the pull request, and `origin` is a folder. The others follow what Paseo's
// auto-archive-on-merge/behavior.test.ts and archive-if-safe.test.ts ask of the parts of the original daemon.
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const SOON = { timeout: 15_000, interval: 100 };
const LIMITS = { limit: 5000, remaining: 4999, resetAt: "2100-01-01T00:00:00Z" };
/** So long nothing happens if nothing should. */
const A_WHILE = 2_500;

let ctx: DaemonTestContext;
let root: string;
let repository: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "auto-archive-")));
  repository = path.join(root, "app");
  const origin = path.join(root, "origin.git");
  git(root, "init", "-q", "--bare", "-b", "main", origin);
  git(root, "init", "-q", "-b", "main", repository);
  git(repository, "config", "user.name", "T");
  git(repository, "config", "user.email", "t@example.com");
  git(repository, "config", `url.${origin}.insteadOf`, "https://github.com/team/app.git");
  git(repository, "remote", "add", "origin", "https://github.com/team/app.git");
  commit(repository, "README.md");
  git(repository, "push", "-q", "-u", "origin", "main");
  ctx = await createDaemonTestContext({ gh: true });
  ctx.daemon.gh.answer(
    { to: "api --hostname github.com --silent user" },
    {
      to: "repo view",
      json: { owner: { login: "team" }, name: "app", parent: null, defaultBranchRef: { name: "main" } },
    },
    { to: "pr view", fails: "no pull requests found" },
    { to: "pr list", json: [] },
    { to: "api graphql", json: { data: { repository: null } } },
  );
  await ctx.client.patchDaemonConfig({ autoArchiveAfterMerge: true });
  await ctx.client.fetchWorkspaces({ subscribe: {} });
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
});

function git(cwd: string, ...args: string[]): string {
  return execFileSync("git", args, { cwd, stdio: "pipe" }).toString().trim();
}

function commit(cwd: string, file: string): void {
  writeFileSync(path.join(cwd, file), "x\n");
  git(cwd, "add", file);
  git(cwd, "-c", "commit.gpgsign=false", "commit", "-q", "-m", file);
}

interface Work {
  id: string;
  folder: string;
}

/** A workspace in a new worktree. */
async function work(name: string): Promise<Work> {
  const { workspace, error } = await ctx.client.createWorkspace({
    source: { kind: "worktree", cwd: repository, baseBranch: "main", worktreeSlug: name, branchName: name },
  });
  if (!workspace) throw new Error(error ?? "no workspace");
  const folder = workspace.workspaceDirectory;
  expect(git(folder, "branch", "--show-current")).toBe(name);
  return { id: workspace.id, folder };
}

/** A worktree with one pushed commit, whose pull request is open. */
async function openRequest(name = "feature"): Promise<Work> {
  const made = await work(name);
  commit(made.folder, `${name}.txt`);
  git(made.folder, "push", "-q", "-u", "origin", name);
  await gitHubSays(made, "open");
  return made;
}

/** From now on, GitHub says this about the pull request, and the daemon has heard it. */
async function gitHubSays({ folder }: Work, state: "open" | "merged", more: { headRefOid?: string } = {}): Promise<void> {
  const branch = git(folder, "branch", "--show-current");
  const request = {
    number: 7,
    url: "https://github.com/team/app/pull/7",
    title: branch,
    state: state.toUpperCase(),
    baseRefName: "main",
    headRefName: branch,
    headRefOid: git(folder, "rev-parse", "HEAD"),
    updatedAt: "2026-01-01T00:00:00Z",
    mergedAt: state === "merged" ? "2026-01-02T00:00:00Z" : null,
    mergeable: "MERGEABLE",
    headRepositoryOwner: { login: "team" },
    statusCheckRollup: [],
    ...more,
  };
  const all = {
    owner: { login: "team" },
    defaultBranchRef: { name: "main" },
    isFork: false,
    parent: null,
    pullRequests: { nodes: [request] },
  };
  const each = Object.fromEntries([0, 1, 2, 3].map((at) => [`t${at}`, all]));
  ctx.daemon.gh.answer(
    { to: `pr list --state all --head ${branch}`, json: [request] },
    { to: "api graphql -f query=query PaseoBatchPullRequestStatus", json: { data: { rateLimit: LIMITS, ...each } } },
  );
  expect((await ctx.client.checkoutRefresh(folder)).success).toBe(true);
}

async function activeIds(): Promise<string[]> {
  return (await ctx.client.fetchWorkspaces()).entries.map((workspace) => workspace.id);
}

async function expectToStay({ id, folder }: Work): Promise<void> {
  await delay(A_WHILE);
  expect(await activeIds()).toContain(id);
  expect(existsSync(folder)).toBe(true);
}

async function expectToLeave({ id, folder }: Work): Promise<void> {
  await expect.poll(activeIds, SOON).not.toContain(id);
  await expect.poll(() => existsSync(folder), SOON).toBe(false);
}

test("shows but does not archive an already-merged PR checked out in another workspace", async () => {
  const merged = await openRequest("merged-feature");
  const unrelated = await work("never-pushed-unrelated");
  expect((await ctx.client.checkoutPrStatus(merged.folder)).status).toMatchObject({ state: "open", isMerged: false });
  expect(await activeIds()).toEqual(expect.arrayContaining([merged.id, unrelated.id]));

  await gitHubSays(merged, "merged");
  await expectToLeave(merged);

  expect((await ctx.client.checkoutRefresh(unrelated.folder)).success).toBe(true);
  expect((await ctx.client.checkoutPrStatus(unrelated.folder)).status).toBeNull();
  expect(await activeIds()).toContain(unrelated.id);

  // The pull request of this checkout still shows, but it was merged before anybody looked.
  git(unrelated.folder, "checkout", "-q", "merged-feature");
  expect((await ctx.client.checkoutRefresh(unrelated.folder)).success).toBe(true);
  expect((await ctx.client.checkoutPrStatus(unrelated.folder)).status).toMatchObject({
    url: "https://github.com/team/app/pull/7",
    headRefName: "merged-feature",
    state: "merged",
    isMerged: true,
  });
  await expectToStay(unrelated);
}, 60_000);

test("keeps uncommitted work, and archives once it is gone", async () => {
  const dirty = await openRequest();
  writeFileSync(path.join(dirty.folder, "notes.txt"), "not saved\n");
  await gitHubSays(dirty, "merged");
  await expectToStay(dirty);
  rmSync(path.join(dirty.folder, "notes.txt"));
  await ctx.client.checkoutRefresh(dirty.folder);
  await expectToLeave(dirty);
}, 60_000);

test("keeps commits that are not in the merged pull request", async () => {
  const further = await openRequest();
  const headRefOid = git(further.folder, "rev-parse", "HEAD");
  commit(further.folder, "more.txt");
  await gitHubSays(further, "open", { headRefOid });
  await gitHubSays(further, "merged", { headRefOid });
  await expectToStay(further);
}, 60_000);

test("keeps a workspace whose pull request got commits from elsewhere", async () => {
  const older = await openRequest();
  await gitHubSays(older, "merged", { headRefOid: "a".repeat(40) });
  await expectToStay(older);
}, 60_000);

test("keeps every workspace while the setting is off", async () => {
  await ctx.client.patchDaemonConfig({ autoArchiveAfterMerge: false });
  const kept = await openRequest();
  await gitHubSays(kept, "merged");
  await expectToStay(kept);
  // It was not seen open since the setting is on.
  await ctx.client.patchDaemonConfig({ autoArchiveAfterMerge: true });
  await ctx.client.checkoutRefresh(kept.folder);
  await expectToStay(kept);
}, 60_000);

test("keeps a folder that Paseo did not make", async () => {
  git(repository, "switch", "-q", "-c", "by-hand");
  commit(repository, "by-hand.txt");
  git(repository, "push", "-q", "-u", "origin", "by-hand");
  const { workspace } = await ctx.client.openProject(repository);
  if (!workspace) throw new Error("no workspace");
  const own = { id: workspace.id, folder: repository };
  await gitHubSays(own, "open");
  await gitHubSays(own, "merged");
  await expectToStay(own);
}, 60_000);

/** Brings an archived workspace back, and lets something change in it. */
async function bringBack({ id, folder }: Work): Promise<void> {
  await ctx.client.restoreWorkspace(id);
  expect(await activeIds()).toContain(id);
  const file = path.join(folder, "seen.txt");
  writeFileSync(file, "x\n");
  await ctx.client.checkoutRefresh(folder);
  rmSync(file);
  await ctx.client.checkoutRefresh(folder);
}

test("a workspace that comes back is not archived again after the same merge", async () => {
  const merged = await openRequest();
  await gitHubSays(merged, "merged");
  await expectToLeave(merged);
  await bringBack(merged);
  await expectToStay(merged);
}, 60_000);

test("a workspace that was away during the merge is not archived when it comes back", async () => {
  const away = await openRequest();
  expect(await ctx.client.archiveWorkspace(away.id)).toMatchObject({ error: null });
  await expectToLeave(away);
  git(repository, "switch", "-q", "feature");
  await gitHubSays({ id: away.id, folder: repository }, "merged");
  git(repository, "switch", "-q", "main");
  await bringBack(away);
  expect((await ctx.client.checkoutPrStatus(away.folder)).status).toMatchObject({ state: "merged" });
  const saved: { workspaceId: string }[] = JSON.parse(
    readFileSync(path.join(ctx.daemon.paseoHome, "projects", "workspaces.v2.json"), "utf8"),
  );
  expect(saved.find((one) => one.workspaceId === away.id)).toMatchObject({
    autoArchivedChangeRequestUrl: "https://github.com/team/app/pull/7",
  });
  await expectToStay(away);
}, 60_000);
