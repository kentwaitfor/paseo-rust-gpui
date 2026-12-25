// Written for the port. Paseo tests the first count in the browser, in
// packages/app/e2e/browser/active-workspace-git-observation.spec.ts, and here only the client of the daemon asks.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { afterEach, beforeEach, expect, test } from "vitest";
import { DaemonClient } from "../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";
import { git } from "../support/git-work.ts";
import { saveSiblingWorktrees } from "../support/sibling-worktrees.ts";

const SOON = { timeout: 15_000, interval: 100 };
/** So long the counts have to stay as they are. */
const A_WHILE = 1_500;
const LIMITS = { limit: 5000, remaining: 4999, resetAt: "2100-01-01T00:00:00Z" };

let ctx: DaemonTestContext;
let root: string;
let siblings: string[];

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "observation-counts-")));
  const repository = path.join(root, "app");
  const origin = path.join(root, "origin.git");
  mkdirSync(repository);
  git(root, ["init", "-q", "--bare", "-b", "main", origin]);
  git(repository, ["init", "-q", "-b", "main"]);
  git(repository, ["config", "user.name", "T"]);
  git(repository, ["config", "user.email", "t@example.com"]);
  git(repository, ["config", `url.${origin}.insteadOf`, "https://github.com/team/app.git"]);
  git(repository, ["remote", "add", "origin", "https://github.com/team/app.git"]);
  writeFileSync(path.join(repository, "README.md"), "x\n");
  git(repository, ["add", "README.md"]);
  git(repository, ["commit", "-q", "-m", "initial"]);
  git(repository, ["push", "-q", "-u", "origin", "main"]);
  const paseoHomeRoot = path.join(root, "home");
  ({ siblings } = saveSiblingWorktrees(repository, path.join(root, "siblings"), paseoHomeRoot, 4));
  ctx = await createDaemonTestContext({ gh: true, mcpEnabled: false, paseoHomeRoot, workDir: root });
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
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
});

async function counts(client: DaemonClient): Promise<{ git: number; forge: number }> {
  const { diagnostic } = await client.collectDiagnostics();
  const count = (name: string) => Number(new RegExp(`${name} observations: (\\d+)`).exec(diagnostic)?.[1]);
  return { git: count("Git"), forge: count("Forge") };
}

test("the diagnostics count the worktrees that this client looks at", async () => {
  const { client, daemon } = ctx;
  const other = new DaemonClient({ url: daemon.url, appVersion: "0.8.0", clientId: "the-other-client" });
  await other.connect();
  try {
    expect((await client.fetchWorkspaces({ subscribe: {} })).entries).toHaveLength(4);
    await delay(A_WHILE);
    expect(await counts(client)).toEqual({ git: 0, forge: 0 });

    // One that follows no workspaces has none watched for it.
    await other.getCheckoutStatus(siblings[0]!);
    await delay(A_WHILE);
    expect([await counts(other), await counts(client)]).toEqual([{ git: 0, forge: 0 }, { git: 0, forge: 0 }]);
    await other.fetchWorkspaces({ subscribe: {} });
    await expect.poll(() => counts(other), SOON).toEqual({ git: 1, forge: 0 });
    expect(await counts(client)).toEqual({ git: 0, forge: 0 });

    await client.getCheckoutStatus(siblings[1]!);
    await client.getCheckoutStatus(siblings[2]!);
    await expect.poll(() => counts(client), SOON).toEqual({ git: 2, forge: 0 });
    expect(await counts(other)).toEqual({ git: 1, forge: 0 });
    expect((await client.openProject(siblings[3]!)).error).toBeNull();
    await expect.poll(() => counts(client), SOON).toEqual({ git: 3, forge: 0 });
  } finally {
    await other.close();
  }
});

test("a worktree counts for the client that made it", async () => {
  const { client } = ctx;
  await client.fetchWorkspaces({ subscribe: {} });
  const made = await client.createWorkspace({
    source: { kind: "worktree", cwd: siblings[0]!, baseBranch: "main", worktreeSlug: "new", branchName: "new" },
  });
  expect(made.error).toBeNull();
  // The new one, and the one that it was made from.
  await expect.poll(() => counts(client), SOON).toEqual({ git: 2, forge: 0 });
});

test("the diagnostics count the open pull requests of the other worktrees", async () => {
  const { client, daemon } = ctx;
  const branch = "sibling-1";
  const request = {
    number: 7,
    url: "https://github.com/team/app/pull/7",
    title: branch,
    state: "OPEN",
    baseRefName: "main",
    headRefName: branch,
    headRefOid: git(siblings[1]!, ["rev-parse", "HEAD"]),
    updatedAt: "2026-01-01T00:00:00Z",
    mergedAt: null,
    mergeable: "MERGEABLE",
    headRepositoryOwner: { login: "team" },
    statusCheckRollup: [],
  };
  const none = { owner: { login: "team" }, defaultBranchRef: { name: "main" }, isFork: false, parent: null };
  const all = { ...none, pullRequests: { nodes: [request] } };
  const each = Object.fromEntries([0, 1, 2, 3].map((at) => [`t${at}`, all]));
  daemon.gh.answer(
    { to: `pr list --state all --head ${branch}`, json: [request] },
    { to: "api graphql -f query=query PaseoBatchPullRequestStatus", json: { data: { rateLimit: LIMITS, ...each } } },
  );
  git(siblings[1]!, ["push", "-q", "-u", "origin", branch]);
  await client.fetchWorkspaces({ subscribe: {} });
  await expect.poll(() => counts(client), SOON).toEqual({ git: 0, forge: 1 });
  await client.getCheckoutStatus(siblings[1]!);
  await expect.poll(() => counts(client), SOON).toEqual({ git: 1, forge: 0 });
});
