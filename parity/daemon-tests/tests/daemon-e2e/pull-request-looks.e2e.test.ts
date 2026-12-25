import { execFileSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const STATUS = "api graphql -f query=query PaseoBatchPullRequestStatus";
const CHECKS = "api graphql -f query=query PaseoBatchPullRequestChecks";
const LIMITS = { limit: 5000, remaining: 4999, resetAt: "2100-01-01T00:00:00Z" };
const SOON = { timeout: 10_000, interval: 50 };

let ctx: DaemonTestContext;
let folders: string[];
let shown: Map<string, Record<string, unknown>>;

beforeEach(async () => {
  folders = [];
  shown = new Map();
  ctx = await createDaemonTestContext({ gh: true });
  ctx.daemon.gh.answer({ to: "api --hostname github.com --silent user" }, { to: "repo view", json: view(null) });
  ctx.client.subscribeRawMessages((message) => {
    if (message.type !== "workspace_update" || message.payload.kind !== "upsert") return;
    const { workspaceDirectory, ...workspace } = message.payload.workspace;
    if (workspaceDirectory) shown.set(workspaceDirectory, workspace);
  });
});

afterEach(async () => {
  await ctx.cleanup();
  for (const folder of folders) rmSync(folder, { recursive: true, force: true });
});

function git(cwd: string, ...args: string[]): void {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  execFileSync("git", [...person, ...args], { cwd });
}

/** A repository with a branch, as a workspace that the client shows. */
async function open(branch: string): Promise<string> {
  const cwd = realpathSync(mkdtempSync(path.join(tmpdir(), "pull-request-looks-")));
  folders.push(cwd);
  git(cwd, "init", "-q", "-b", "main");
  git(cwd, "commit", "-q", "--allow-empty", "-m", "one");
  git(cwd, "remote", "add", "origin", "git@github.com:team/app.git");
  git(cwd, "switch", "-q", "-c", branch);
  await ctx.client.openProject(cwd);
  return cwd;
}

const show = () => ctx.client.fetchWorkspaces({ subscribe: {} });

/** What `gh repo view` prints. */
function view(parent: object | null) {
  return { owner: { login: "team" }, name: "app", parent, defaultBranchRef: { name: "main" } };
}

function request(number: number, branch: string, more: object = {}) {
  return {
    number,
    url: `https://github.com/team/app/pull/${number}`,
    title: branch,
    state: "OPEN",
    baseRefName: "main",
    headRefName: branch,
    headRefOid: String(number).repeat(40),
    updatedAt: "2026-01-01T00:00:00Z",
    mergedAt: null,
    mergeable: "MERGEABLE",
    headRepositoryOwner: { login: "team" },
    ...more,
  };
}

function repository(nodes: object[], more: object = {}) {
  return {
    owner: { login: "team" },
    defaultBranchRef: { name: "main" },
    isFork: false,
    parent: null,
    pullRequests: { nodes },
    ...more,
  };
}

function checks(status: string, conclusion: string | null) {
  const run = {
    __typename: "CheckRun",
    databaseId: 5,
    name: "build",
    status,
    conclusion,
    detailsUrl: null,
    startedAt: null,
    completedAt: null,
    checkSuite: { workflowRun: { databaseId: 9, workflow: { name: "CI" } } },
  };
  const commit = { statusCheckRollup: { contexts: { nodes: [run] } } };
  return { pullRequest: { commits: { nodes: [{ commit }] } } };
}

const answer = (to: string, parts: object) => ({ to, json: { data: { rateLimit: LIMITS, ...parts } } });

const asked = (words: string) => {
  const lines = ctx.daemon.gh.calls().map(({ args }) => args.join(" "));
  return lines.filter((line) => line.startsWith(words));
};

test("the list of workspaces shows their pull requests, which are looked at again while checks run", async () => {
  const [work, other] = [await open("work"), await open("other")];
  const all = repository([request(7, "work"), request(8, "other")]);
  const running = checks("IN_PROGRESS", null);
  ctx.daemon.gh.answer(answer(STATUS, { t0: all, t1: all }), answer(CHECKS, { t0: running, t1: running }));
  // Paseo also asks about each one alone when it reads a workspace for the first time.
  const rollup = { statusCheckRollup: [{ __typename: "CheckRun", name: "build", workflowName: "CI" }] };
  ctx.daemon.gh.answer(
    { to: "pr view", fails: "no pull requests found" },
    { to: "pr list --state all --head work", json: [request(7, "work", rollup)] },
    { to: "pr list --state all --head other", json: [request(8, "other", rollup)] },
    { to: "api graphql -f query=\nquery PullRequestStatusFacts", json: { data: { repository: null } } },
  );
  await show();
  const build = { name: "build", url: null, workflow: "CI" };
  await vi.waitFor(() => {
    expect(shown.get(work)).toMatchObject({
      forge: "github",
      forgeWeb: { host: "github.com" },
      githubRuntime: {
        featuresEnabled: true,
        error: null,
        pullRequest: {
          number: 7,
          title: "work",
          state: "open",
          isMerged: false,
          checks: [{ ...build, status: "pending" }],
          checksStatus: "pending",
          repoOwner: "team",
          repoName: "app",
        },
      },
    });
    expect(shown.get(other)).toMatchObject({ githubRuntime: { pullRequest: { number: 8 } } });
  }, SOON);
  expect(await ctx.client.getCheckoutStatus(work)).toMatchObject({ forgeWeb: { host: "github.com" } });

  const done = checks("COMPLETED", "SUCCESS");
  ctx.daemon.gh.answer(answer(CHECKS, { t0: done, t1: done }));
  await vi.waitFor(
    () => {
      for (const folder of [work, other])
        expect(shown.get(folder)).toMatchObject({
          githubRuntime: { pullRequest: { checks: [{ ...build, status: "success" }], checksStatus: "success" } },
        });
    },
    { timeout: 40_000, interval: 200 },
  );
}, 90_000);

test("a new commit in a workspace is asked about right away", async () => {
  const cwd = await open("work");
  ctx.daemon.gh.answer(answer(STATUS, { t0: repository([]) }));
  await show();
  await vi.waitFor(() => expect(shown.get(cwd)).toMatchObject({ githubRuntime: { featuresEnabled: true } }), SOON);
  await ctx.client.checkoutPrStatus(cwd);
  ctx.daemon.gh.answer(
    answer(STATUS, { t0: repository([request(7, "work", { state: "CLOSED" })]) }),
    answer(CHECKS, { t0: checks("COMPLETED", "FAILURE") }),
  );
  git(cwd, "commit", "-q", "--allow-empty", "-m", "two");
  await vi.waitFor(
    () =>
      expect(shown.get(cwd)).toMatchObject({
        githubRuntime: { pullRequest: { number: 7, state: "closed", checksStatus: "failure" } },
      }),
    SOON,
  );
}, 60_000);

test("the pull request of a fork is looked for where the fork came from", async () => {
  const parent = { owner: { login: "origin-team" }, name: "app" };
  ctx.daemon.gh.answer({ to: "repo view", json: view(parent) });
  const cwd = await open("work");
  const fork = `${STATUS} {\n  rateLimit { limit remaining resetAt }\n  t0: repository(owner: "origin-team"`;
  const own = request(7, "work", { url: "https://github.com/origin-team/app/pull/7" });
  const foreign = request(9, "work", { headRepositoryOwner: { login: "somebody" } });
  ctx.daemon.gh.answer(
    answer(STATUS, { t0: repository([], { isFork: true, parent }) }),
    answer(fork, { t0: repository([foreign, own], { owner: { login: "origin-team" } }) }),
    answer(CHECKS, { t0: checks("COMPLETED", "SUCCESS") }),
  );
  await show();
  await vi.waitFor(
    () =>
      expect(shown.get(cwd)).toMatchObject({
        forgeWeb: { host: "github.com", referenceRepository: "origin-team/app" },
        githubRuntime: { pullRequest: { number: 7, repoOwner: "origin-team", checksStatus: "success" } },
      }),
    SOON,
  );
});

test("the looks stop when GitHub allows only few more questions", async () => {
  const cwd = await open("work");
  const low = { limit: 5000, remaining: 2000, resetAt: "2100-01-01T00:00:00Z" };
  ctx.daemon.gh.answer({ to: STATUS, json: { data: { rateLimit: low, t0: repository([request(7, "work")]) } } });
  await show();
  await vi.waitFor(() => expect(asked(STATUS)).toHaveLength(1), SOON);
  await ctx.client.checkoutPrStatus(cwd);
  git(cwd, "commit", "-q", "--allow-empty", "-m", "two");
  await new Promise((resolve) => setTimeout(resolve, 4_000));
  expect(asked(STATUS)).toHaveLength(1);
  expect(asked(CHECKS)).toEqual([]);
});

test("a workspace shows when the user is not signed in any more", async () => {
  const cwd = await open("work");
  ctx.daemon.gh.answer(answer(STATUS, { t0: repository([]) }));
  await show();
  await vi.waitFor(() => expect(shown.get(cwd)).toMatchObject({ githubRuntime: { featuresEnabled: true } }), SOON);
  await ctx.client.checkoutPrStatus(cwd);
  const fails = "To get started with GitHub CLI, please run: gh auth login";
  ctx.daemon.gh.answer({ to: "", fails });
  git(cwd, "commit", "-q", "--allow-empty", "-m", "two");
  await vi.waitFor(
    () =>
      expect(shown.get(cwd)).toMatchObject({
        forge: "github",
        githubRuntime: { featuresEnabled: false, pullRequest: null, error: null },
      }),
    SOON,
  );
});

test("the code host is asked again right after an agent changed a pull request", async () => {
  const cwd = await open("work");
  const find = "pr list --state all --head work";
  ctx.daemon.gh.answer(
    answer(STATUS, { t0: repository([]) }),
    { to: "pr view", fails: "no pull requests found" },
    { to: "pr list", json: [] },
    { to: "api graphql -f query=\nquery PullRequestStatusFacts", json: { data: { repository: null } } },
  );
  await show();
  await vi.waitFor(() => {
    expect(shown.get(cwd)).toMatchObject({ githubRuntime: { featuresEnabled: true, pullRequest: null } });
  }, SOON);
  ctx.daemon.gh.answer({ to: find, json: [request(7, "work", { statusCheckRollup: [] })] });
  const agent = await ctx.client.createAgent({ provider: "codex", cwd, title: "agent" });
  await ctx.client.waitForFinish(agent.id, 15_000);
  const before = asked(find).length;
  await ctx.client.sendMessage(agent.id, "run: echo gh pr create");
  await vi.waitFor(() => {
    expect(shown.get(cwd)).toMatchObject({ githubRuntime: { pullRequest: { number: 7, state: "open" } } });
  }, SOON);
  expect(asked(find).length).toBe(before + 1);
}, 60_000);
