import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const TARGET = "api graphql -f query=\nquery PullRequestCheckoutTarget(";
const ORIGIN = "git@github.com:team/app.git";
const FORK = "git@github.com:Ann/app.git";
const FROM_FORK = { kind: "change_request", forge: "github", number: 7, headRepository: "Ann/app" };
const VIEW = {
  to: "repo view",
  json: { owner: { login: "team" }, name: "app", parent: null, defaultBranchRef: { name: "main" } },
};
const BLOCKED = "Scripts are blocked for PR #7 from Ann/app. Run setup to allow them.";

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

// `origin` has the pull requests 7 and 8 for the branch `fix`. The fork has 7 as `fix`, and `origin` has 8 as `fix`.
beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "pull-request-worktrees-")));
  cwd = path.join(root, "here");
  mkdirSync(cwd);
  git("init", "-q", "-b", "main");
  git("config", "commit.gpgsign", "false");
  const start = commit("one");
  git("remote", "add", "origin", ORIGIN);
  // What is on GitHub is on this machine.
  for (const [name, address] of [["there", ORIGIN], ["fork", FORK]] as const) {
    const folder = path.join(root, `${name}.git`);
    git("init", "-q", "--bare", "-b", "main", folder);
    git("config", `url.${folder}.insteadOf`, address);
  }
  git("push", "-q", "origin", "main");
  const own = commit("own");
  git("push", "-q", "origin", "HEAD:refs/heads/fix", "HEAD:refs/pull/8/head");
  git("reset", "-q", "--hard", start);
  const foreign = commit("foreign");
  git("push", "-q", "origin", "HEAD:refs/pull/7/head");
  git("push", "-q", FORK, "HEAD:refs/heads/fix");
  git("reset", "-q", "--hard", start);
  commits = { start, own, foreign };
  ctx = await createDaemonTestContext({ gh: true });
  ctx.daemon.gh.answer({ to: "api --hostname github.com --silent user" }, VIEW);
}, 60_000);

let commits: { start: string; own: string; foreign: string };

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

function git(...args: string[]): string {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  return execFileSync("git", [...person, ...args], { cwd, encoding: "utf8", stdio: "pipe" }).trim();
}

function commit(text: string): string {
  writeFileSync(path.join(cwd, "file.txt"), `${text}\n`);
  git("add", ".");
  git("commit", "-q", "-m", text);
  return git("rev-parse", "HEAD");
}

function knows(found: object | null): void {
  const { gh } = ctx.daemon;
  gh.answer({ to: TARGET, json: { data: { repository: { pullRequest: found } } } });
}

const OWN = {
  number: 8,
  baseRefName: "main",
  headRefName: "fix",
  isCrossRepository: false,
  headRepositoryOwner: { login: "team" },
  headRepository: { sshUrl: ORIGIN, url: "https://github.com/team/app" },
};
const FOREIGN = {
  ...OWN,
  number: 7,
  isCrossRepository: true,
  headRepositoryOwner: { login: "Ann" },
  headRepository: { sshUrl: FORK, url: "https://github.com/Ann/app" },
};

type Source = Omit<Extract<Parameters<DaemonTestContext["client"]["createWorkspace"]>[0]["source"], { kind: "worktree" }>, "kind">;

const create = (source: Source) => ctx.client.createWorkspace({ source: { kind: "worktree", cwd, ...source } });

const request = (number: number, forge?: string) => ({
  checkoutSource: { kind: "change_request" as const, number, ...(forge ? { forge } : {}) },
});

async function made(source: Source) {
  const { workspace, error, setupSkippedReason } = await create(source);
  expect(error).toBeNull();
  const folder = workspace!.workspaceDirectory;
  const within = (...args: string[]) => git("-C", folder, ...args);
  const note = within("rev-parse", "--path-format=absolute", "--git-path", "paseo/worktree.json");
  return {
    id: workspace!.id,
    folder,
    name: path.basename(folder),
    skipped: setupSkippedReason,
    branch: within("branch", "--show-current"),
    head: within("rev-parse", "HEAD"),
    note: JSON.parse(readFileSync(note, "utf8")) as object,
  };
}

/** The settings of the repository for one branch or remote. */
function settings(of: string): Record<string, string> {
  const lines = git("config", "--local", "--list").split("\n");
  const entries = lines.filter((line) => line.startsWith(`${of}.`)).map((line) => line.slice(of.length + 1));
  return Object.fromEntries(entries.map((line) => [line.split("=", 1)[0], line.slice(line.indexOf("=") + 1)]));
}

function remoteFor(number: number, address: string, head: string, isFork: boolean): string {
  const digest = createHash("sha256").update(JSON.stringify([address, head, isFork]));
  return `paseo-pr-${number}-${digest.digest("hex")}`;
}

test("the branch of a pull request in the same repository keeps its name", async () => {
  knows(OWN);
  const own = await made({ action: "checkout", githubPrNumber: 8 });
  expect(own).toMatchObject({ name: "fix", branch: "fix", head: commits.own, skipped: undefined });
  // The setup writes something of its own into the note.
  const { version: _, runtime: __, ...note } = own.note as Record<string, unknown>;
  expect(note).toEqual({
    baseRefName: "main",
    baseRef: "refs/remotes/origin/main",
    changeRequestLookupTarget: { headRef: "fix", changeRequestNumber: 8, localBranchName: "fix" },
  });
  expect(settings("branch.fix")).toEqual({ remote: "origin", merge: "refs/heads/fix" });
  const target = ctx.daemon.gh.calls().map(({ args }) => args).find((args) => args.join(" ").startsWith(TARGET));
  expect(target?.slice(4)).toEqual(["-F", "owner=team", "-F", "name=app", "-F", "number=8"]);

  // A second one gets another name, and still sends its commits to the pull request.
  const second = await made({ ...request(8, "github"), worktreeSlug: "again" });
  expect(second).toMatchObject({ name: "again", branch: "fix-1", head: commits.own });
  const remote = remoteFor(8, path.join(root, "there.git"), "fix", false);
  expect(settings("branch.fix-1")).toEqual({ pushremote: remote, remote: "origin", merge: "refs/heads/fix" });
  expect(settings(`remote.${remote}`)).toEqual({ url: path.join(root, "there.git"), push: "HEAD:refs/heads/fix" });
}, 60_000);

test("nothing of a fork runs before the user allows it", async () => {
  knows(FOREIGN);
  const fork = await made({ action: "checkout", ...request(7) });
  expect(fork).toMatchObject({ name: "ann-fix", branch: "ann/fix", head: commits.foreign, skipped: BLOCKED });
  expect(fork.note).toEqual({
    version: 1,
    baseRefName: "main",
    baseRef: "refs/remotes/origin/main",
    changeRequestLookupTarget: {
      headRef: "fix",
      headRepositoryOwner: "Ann",
      changeRequestNumber: 7,
      localBranchName: "ann/fix",
    },
    untrustedSource: FROM_FORK,
  });
  const remote = remoteFor(7, FORK, "fix", true);
  const { paseountrustedsource: ofBranch, ...branch } = settings("branch.ann/fix");
  expect(branch).toEqual({ pushremote: remote, remote, merge: "refs/heads/fix" });
  expect(JSON.parse(ofBranch!)).toEqual(FROM_FORK);
  const { paseountrustedsource: ofRemote, ...rest } = settings(`remote.${remote}`);
  const fetch = `+refs/heads/fix:refs/remotes/${remote}/fix`;
  expect(rest).toEqual({ url: FORK, push: "HEAD:refs/heads/fix", fetch });
  expect(JSON.parse(ofRemote!)).toEqual(FROM_FORK);

  const setup = await ctx.client.fetchWorkspaceSetupStatus(fork.id);
  expect(setup.snapshot).toMatchObject({ status: "blocked", blockedSource: FROM_FORK });
  const script = await ctx.client.startWorkspaceScript(fork.id, "any");
  expect(script.error).toBe(BLOCKED);

  // Another workspace in the same folder has the same code.
  const beside = await ctx.client.createWorkspace({ source: { kind: "directory", path: fork.folder } });
  expect((await ctx.client.startWorkspaceScript(beside.workspace!.id, "any")).error).toBe(BLOCKED);
}, 60_000);

test("later worktrees with the commits of a fork are not trusted either", async () => {
  knows(FOREIGN);
  const { branch } = await made(request(7));
  const remote = remoteFor(7, FORK, "fix", true);
  const again = await made({ action: "checkout", refName: branch });
  expect(again).toMatchObject({ branch: "ann/fix-1", head: commits.foreign, skipped: BLOCKED });
  expect(again.note).toMatchObject({ untrustedSource: FROM_FORK });
  for (const refName of [branch, `${remote}/fix`]) {
    const next = await made({ action: "branch-off", refName, branchName: "next" });
    expect(next).toMatchObject({ head: commits.foreign, skipped: BLOCKED });
    git("config", "--unset", `branch.${next.branch}.paseoUntrustedSource`);
  }
  const free = await made({ action: "branch-off", branchName: "free" });
  expect(free).toMatchObject({ head: commits.start, skipped: undefined });
}, 60_000);

test("a new branch can start from a pull request", async () => {
  knows(OWN);
  const own = await made({ action: "branch-off", ...request(8), branchName: "more" });
  expect(own).toMatchObject({ branch: "more", head: commits.own, skipped: undefined });
  expect(own.note).toMatchObject({ baseRefName: "fix", baseRef: "refs/remotes/origin/fix" });
  expect(settings("branch.more")).toEqual({});
  expect(git("rev-parse", "refs/paseo/change-requests/8")).toBe(commits.own);

  knows(FOREIGN);
  const foreign = await made({ action: "branch-off", ...request(7), worktreeSlug: "Mine too" });
  expect(foreign).toMatchObject({ name: "mine-too", branch: "mine-too", head: commits.foreign, skipped: BLOCKED });
  expect(foreign.note).toMatchObject({
    baseRef: "refs/remotes/origin/main",
    firstAgentBranchAutoName: { status: "pending", placeholderBranchName: "mine-too" },
    untrustedSource: FROM_FORK,
  });
}, 60_000);

test("a fork of the user finds the pull request at the original", async () => {
  git("remote", "rename", "origin", "source");
  git("remote", "add", "origin", FORK);
  knows({ ...FOREIGN, headRepository: null, headRepositoryOwner: null, baseRefName: "gone" });
  const gone = await made(request(7));
  expect(gone).toMatchObject({ branch: "pr-7/fix", name: "pr-7-fix", head: commits.foreign });
  expect(gone.note).toEqual({
    version: 1,
    baseRefName: "gone",
    changeRequestLookupTarget: { headRef: "fix", changeRequestNumber: 7, localBranchName: "pr-7/fix" },
    untrustedSource: { ...FROM_FORK, headRepository: "unknown repository" },
  });
  expect(Object.keys(settings("branch.pr-7/fix"))).toEqual(["paseountrustedsource"]);
}, 60_000);

test("no worktree is made if the pull request cannot be had", async () => {
  const branches = git("branch");
  const refused = async (source: Source, message: string) => {
    const { workspace, error, errorCode } = await create(source);
    expect({ workspace, error, errorCode }).toEqual({ workspace: null, error: message, errorCode: "unknown" });
  };
  ctx.daemon.gh.answer({ to: "repo view", fails: "no such repository" });
  await refused(request(11), "Unable to resolve GitHub repository for pull request checkout");
  ctx.daemon.gh.answer(VIEW);
  const other = "Checkout source is for gitlab, but this workspace resolved to github";
  await refused(request(7, "gitlab"), other);
  knows(null);
  await refused(request(9), "Pull request not found");
  knows({ ...OWN, number: 10 });
  const attempted = "Unable to fetch change request refs into refs/heads/fix: origin refs/pull/10/head";
  await refused(request(10), `${attempted}\nfatal: couldn't find remote ref refs/pull/10/head\n`);
  expect(git("branch")).toBe(branches);
}, 60_000);

test("older apps can ask with the older request", async () => {
  knows(FOREIGN);
  const old = await ctx.client.createPaseoWorktree({ cwd, githubPrNumber: 7, refName: "other" });
  expect(old).toMatchObject({ error: null, setupSkippedReason: BLOCKED });
  expect(git("branch", "--list", "ann/*")).toContain("ann/other");
}, 60_000);

test("a new agent can get the worktree of a pull request", async () => {
  const config = { provider: "mock", model: "ten-second-stream", cwd };
  knows(FOREIGN);
  const agent = await ctx.client.createAgent({ ...config, worktree: { mode: "checkout-pr", prNumber: 7 } });
  const within = (...args: string[]) => git("-C", agent.cwd, ...args);
  expect([within("branch", "--show-current"), within("rev-parse", "HEAD")]).toEqual(["ann/fix", commits.foreign]);
  const setup = await ctx.client.fetchWorkspaceSetupStatus(agent.workspaceId!);
  expect(setup.snapshot).toMatchObject({ status: "blocked", blockedSource: FROM_FORK });

  knows(null);
  const none = ctx.client.createAgent({ ...config, worktree: { mode: "checkout-pr", prNumber: 9 } });
  await expect(none).rejects.toThrow("Pull request not found");
}, 60_000);
