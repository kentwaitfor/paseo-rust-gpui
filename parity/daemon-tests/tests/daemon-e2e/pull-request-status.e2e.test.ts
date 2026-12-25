import { execFileSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const SIGNED_IN = { to: "api --hostname github.com --silent user" };
const NOTHING = { fails: 'no pull requests found for branch "work"' };
const REPOSITORY = {
  owner: { login: "team" },
  name: "app",
  parent: null,
  defaultBranchRef: { name: "main" },
};

let ctx: DaemonTestContext;
let cwd: string;

beforeEach(async () => {
  cwd = realpathSync(mkdtempSync(path.join(tmpdir(), "pull-request-status-")));
  git("init", "-q", "-b", "main");
  git("commit", "-q", "--allow-empty", "-m", "one");
  git("remote", "add", "origin", "git@github.com:team/app.git");
  git("switch", "-q", "-c", "work");
});

afterEach(async () => {
  await ctx?.cleanup();
  rmSync(cwd, { recursive: true, force: true });
});

function git(...args: string[]): string {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  return execFileSync("git", [...person, ...args], { cwd, encoding: "utf8" }).trim();
}

/** A pull request as `gh` prints it. */
function printed(more: object = {}) {
  return {
    number: 7,
    url: "https://github.com/team/app/pull/7",
    title: "Work",
    state: "OPEN",
    isDraft: false,
    baseRefName: "main",
    headRefName: "work",
    headRefOid: "1".repeat(40),
    updatedAt: "2026-01-01T00:00:00Z",
    mergedAt: null,
    reviewDecision: "",
    mergeable: "MERGEABLE",
    headRepositoryOwner: { login: "team" },
    statusCheckRollup: [],
    ...more,
  };
}

async function start(gh = true): Promise<void> {
  ctx = await createDaemonTestContext({ gh });
  if (gh) ctx.daemon.gh.answer(SIGNED_IN);
}

async function status() {
  const { requestId: _, ...payload } = await ctx.client.checkoutPrStatus(cwd);
  return payload;
}

const commands = () => ctx.daemon.gh.calls().map(({ args }) => args.slice(0, 2).join(" "));

test("an open pull request is shown with its checks and what may be done with it", async () => {
  await start();
  const run = {
    __typename: "CheckRun",
    status: "COMPLETED",
    conclusion: "SUCCESS",
    startedAt: "2026-01-01T00:00:00Z",
  };
  const checks = [
    { ...run, name: "build", conclusion: "FAILURE", completedAt: "2026-01-01T00:01:00Z", workflowName: "CI" },
    { ...run, name: "lint", completedAt: "2026-01-01T01:02:05Z", detailsUrl: "https://example.com/lint" },
    { ...run, name: "build", completedAt: "2026-01-01T00:02:00Z", workflowName: "CI" },
    { ...run, name: "docs", conclusion: "NEUTRAL", completedAt: "2026-01-01T00:00:00Z", workflowName: "" },
    { ...run, name: "old", conclusion: "CANCELLED", startedAt: null, completedAt: null },
    { __typename: "StatusContext", context: "deploy", state: "PENDING", targetUrl: "https://example.com/deploy" },
    { __typename: "Another", name: "unknown" },
  ];
  const request = {
    mergeStateStatus: "BLOCKED",
    autoMergeRequest: { enabledAt: "2026-01-02T00:00:00Z", mergeMethod: "SQUASH", enabledBy: { login: "kim" } },
    viewerCanDisableAutoMerge: true,
    viewerCanUpdateBranch: true,
    isMergeQueueEnabled: true,
  };
  const repository = { autoMergeAllowed: true, squashMergeAllowed: true, viewerDefaultMergeMethod: "SQUASH" };
  ctx.daemon.gh.answer(
    { to: "pr view", json: printed({ statusCheckRollup: checks, reviewDecision: "CHANGES_REQUESTED" }) },
    { to: "api graphql", json: { data: { repository: { ...repository, pullRequest: request } } } },
  );

  const github = {
    mergeStateStatus: "BLOCKED",
    autoMergeRequest: { enabledAt: "2026-01-02T00:00:00Z", mergeMethod: "SQUASH", enabledBy: "kim" },
    viewerCanEnableAutoMerge: false,
    viewerCanDisableAutoMerge: true,
    viewerCanMergeAsAdmin: false,
    viewerCanUpdateBranch: true,
    repository: {
      autoMergeAllowed: true,
      mergeCommitAllowed: false,
      squashMergeAllowed: true,
      rebaseMergeAllowed: false,
      viewerDefaultMergeMethod: "SQUASH",
    },
    isMergeQueueEnabled: true,
    isInMergeQueue: false,
  };
  expect(await status()).toEqual({
    cwd,
    githubFeaturesEnabled: true,
    authState: "authenticated",
    forge: "github",
    error: null,
    status: {
      forge: "github",
      projectPath: "team/app",
      number: 7,
      url: "https://github.com/team/app/pull/7",
      title: "Work",
      state: "open",
      baseRefName: "main",
      headRefName: "work",
      isMerged: false,
      isDraft: false,
      mergeable: "MERGEABLE",
      checks: [
        { name: "build", status: "success", url: null, workflow: "CI", duration: "2m" },
        { name: "lint", status: "success", url: "https://example.com/lint", duration: "1h 2m 5s" },
        { name: "docs", status: "skipped", url: null, duration: "0s" },
        { name: "old", status: "cancelled", url: null },
        { name: "deploy", status: "pending", url: "https://example.com/deploy" },
      ],
      checksStatus: "pending",
      reviewDecision: "changes_requested",
      repoOwner: "team",
      repoName: "app",
      github,
      forgeSpecific: { forge: "github", ...github },
    },
  });
  expect(ctx.daemon.gh.calls().every(({ host }) => host === null)).toBe(true);
});

test("without an open pull request, the last one for the commit that is checked out counts", async () => {
  await start();
  const commit = git("rev-parse", "HEAD");
  const closed = (number: number, more: object) =>
    printed({ number, url: `https://github.com/team/app/pull/${number}`, state: "CLOSED", ...more });
  ctx.daemon.gh.answer(
    { to: "pr view", ...NOTHING },
    { to: "repo view", json: REPOSITORY },
    {
      to: "pr list --state all --head work --limit 10",
      json: [
        closed(1, { headRefOid: commit, state: "MERGED", mergedAt: "2026-01-01T00:00:00Z" }),
        closed(2, { updatedAt: "2026-02-01T00:00:00Z" }),
        closed(3, { state: "OPEN", headRepositoryOwner: { login: "somebody" } }),
        closed(4, { state: "OPEN", headRefName: "work-2" }),
      ],
    },
  );
  expect(await status()).toMatchObject({ status: { number: 1, state: "merged", isMerged: true } });
  expect(await status()).toMatchObject({ status: { number: 1 } });
});

test("a merged pull request of the main branch is not shown", async () => {
  await start();
  git("switch", "-q", "main");
  const merged = printed({ headRefName: "main", state: "MERGED", mergedAt: "2026-01-01T00:00:00Z" });
  ctx.daemon.gh.answer(
    { to: "pr view", json: merged },
    { to: "pr list", json: [merged] },
    { to: "repo view", json: REPOSITORY },
  );
  expect(await status()).toEqual({
    cwd,
    status: null,
    githubFeaturesEnabled: true,
    authState: "authenticated",
    forge: "github",
    error: null,
  });
});

test("a pull request from a fork is found where the fork came from", async () => {
  await start();
  const parent = { owner: { login: "origin-team" }, name: "app" };
  const of = (number: number, login: string) =>
    printed({
      number,
      url: `https://github.com/origin-team/app/pull/${number}`,
      headRepositoryOwner: { login },
      state: "CLOSED",
    });
  ctx.daemon.gh.answer(
    { to: "pr view", ...NOTHING },
    { to: "repo view", json: { ...REPOSITORY, parent } },
    {
      to: "api repos/origin-team/app/pulls?state=all&per_page=100&head=team%3Awork",
      json: [{ number: 9 }, { number: 8 }, { number: 6 }, { number: 5, head: { sha: git("rev-parse", "HEAD") } }],
    },
    { to: "pr view 9 --repo origin-team/app", json: of(9, "lee") },
    { to: "pr view 8 --repo origin-team/app", json: of(8, "team") },
    { to: "pr view 5 --repo origin-team/app", json: of(5, "team") },
  );
  expect(await status()).toMatchObject({ status: { number: 8, projectPath: "origin-team/app" }, error: null });
});

test("the branch on the remote counts, also when it has another name or is somebody else's", async () => {
  await start();
  git("remote", "add", "lee", "https://github.com/lee/app.git");
  git("config", "branch.work.remote", "lee");
  git("config", "branch.work.merge", "refs/heads/there");
  const theirs = { headRefName: "there", headRepositoryOwner: { login: "lee" } };
  ctx.daemon.gh.answer(
    { to: "pr view", json: printed({ headRefName: "work" }) },
    { to: "pr list --state all --head there", json: [printed({ number: 3 }), printed({ ...theirs, number: 4 })] },
  );
  expect(await status()).toMatchObject({ status: { number: 4, headRefName: "there" } });
});

test("clients hear why there is no answer", async () => {
  await start();
  const { gh } = ctx.daemon;
  const reload = async () => {
    await ctx.client.checkoutRefresh(cwd);
    return status();
  };
  const signIn = SIGNED_IN.to;
  gh.answer({ to: signIn, fails: "To get started with GitHub CLI, please run:  gh auth login" });
  const none = { cwd, status: null, forge: "github", error: null };
  expect(await status()).toEqual({ ...none, githubFeaturesEnabled: false, authState: "unauthenticated" });
  gh.answer({ to: signIn, fails: "error connecting to api.github.com" });
  const failed = (command: string) => ({ code: "UNKNOWN", message: `GitHub CLI command failed: gh ${command}` });
  expect(await reload()).toEqual({
    ...none,
    githubFeaturesEnabled: false,
    authState: "error",
    error: failed(signIn),
  });
  gh.answer({ to: signIn }, { to: "pr view", json: printed() });
  expect(await reload()).toMatchObject({ status: { number: 7 }, error: null });

  // A host that fails for a moment does not hide what was known.
  gh.answer({ to: "pr view", fails: "HTTP 502" });
  expect(await reload()).toMatchObject({ status: { number: 7 }, authState: "authenticated", error: null });
});

test("checks that the user may not see are left out", async () => {
  await start();
  const fields = "number,url,title,state,isDraft,baseRefName,headRefName,headRefOid,updatedAt";
  const all = `pr view --json ${fields},mergedAt,reviewDecision,mergeable,headRepositoryOwner`;
  const { statusCheckRollup: _, ...plain } = printed();
  ctx.daemon.gh.answer(
    { to: all, json: plain },
    { to: `${all},statusCheckRollup`, fails: "GraphQL: Resource not accessible (statusCheckRollup)" },
  );
  expect(await status()).toMatchObject({ status: { number: 7, checks: [], checksStatus: "none" }, error: null });
});

test("a repository that is not on GitHub is not asked about there", async () => {
  await start();
  const nothing = { cwd, status: null, githubFeaturesEnabled: false, error: null };
  git("remote", "set-url", "origin", path.join(cwd, "elsewhere"));
  // The client reads a missing code host as GitHub.
  expect(await status()).toEqual({ ...nothing, authState: "no_remote", forge: "github" });
  expect(commands()).toEqual([]);
  git("remote", "set-url", "origin", "https://git.example.com/team/app.git");
  ctx.daemon.gh.answer({ to: "auth token", fails: "no oauth token found for git.example.com" });
  await ctx.client.checkoutRefresh(cwd);
  expect(await status()).toEqual({ ...nothing, authState: "unauthenticated", forge: "git.example.com" });
});

test("a company's own GitHub is asked for its repositories", async () => {
  await start();
  const host = "git.example.com";
  git("remote", "set-url", "origin", `https://${host}/team/app.git`);
  ctx.daemon.gh.answer(
    { to: `auth token --hostname ${host}` },
    { to: `api --hostname ${host} --silent user` },
    { to: "pr view", json: printed({ url: `https://${host}/team/app/pull/7` }) },
  );
  expect(await status()).toMatchObject({ forge: "github", status: { number: 7, projectPath: "team/app" } });
  const asked = ctx.daemon.gh.calls().filter(({ args }) => args[0] === "pr");
  expect(asked.length).toBeGreaterThan(0);
  expect(asked.every((call) => call.host === host)).toBe(true);
});

test("without gh, clients hear that it is missing", async () => {
  await start(false);
  const expected = { cwd, status: null, forge: "github", error: null };
  expect(await status()).toEqual({ ...expected, githubFeaturesEnabled: false, authState: "cli_missing" });
});

test("clients that follow a workspace hear of its pull request, and what is new after a refresh", async () => {
  await start();
  ctx.daemon.gh.answer({ to: "pr view", json: printed() });
  const titles: (string | null | undefined)[] = [];
  ctx.client.on("checkout_status_update", ({ payload }) => {
    if (payload.cwd === cwd && payload.prStatus?.forge === "github" && payload.prStatus.status) {
      titles.push(payload.prStatus.status.title);
    }
  });
  const { workspace } = await ctx.client.openProject(cwd);
  if (!workspace) throw new Error("no workspace");
  const events = ctx.client.observeEvents(["checkout_status_update"]);
  await events.ready;
  expect(await status()).toMatchObject({ status: { title: "Work" } });
  await vi.waitFor(() => expect(titles.at(-1)).toBe("Work"), { timeout: 15_000 });
  ctx.daemon.gh.answer({ to: "pr view", json: printed({ title: "Better" }) });
  await ctx.client.checkoutRefresh(cwd);
  await vi.waitFor(() => expect(titles.at(-1)).toBe("Better"), { timeout: 15_000 });
});
