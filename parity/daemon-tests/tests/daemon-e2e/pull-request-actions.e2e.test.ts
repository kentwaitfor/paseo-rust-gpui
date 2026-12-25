import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const FACTS = "api graphql -f query=\nquery PullRequestStatusFacts";
const POST = "api -X POST";
const TEXT = { title: "Greet the world", body: "It was too quiet." };
const OPENED = { html_url: "https://github.com/team/app/pull/7", number: 7 };

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "pull-request-actions-")));
  cwd = path.join(root, "here");
  const there = path.join(root, "there.git");
  mkdirSync(cwd);
  git("init", "-q", "--bare", "-b", "main", there);
  git("init", "-q", "-b", "main");
  git("config", "commit.gpgsign", "false");
  write("one");
  git("add", ".");
  git("commit", "-q", "-m", "one");
  git("remote", "add", "origin", "git@github.com:team/app.git");
  // What is pushed to GitHub stays on this machine.
  git("config", `url.${there}.pushInsteadOf`, "git@github.com:team/app.git");
  git("push", "-q", "-u", "origin", "main");
  git("switch", "-q", "-c", "work");
  write("two");
  git("commit", "-q", "-a", "-m", "two");
  ctx = await createDaemonTestContext({ gh: true });
  ctx.daemon.gh.answer({ to: "api --hostname github.com --silent user" }, { to: POST, json: OPENED });
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

const write = (text: string) => writeFileSync(path.join(cwd, "file.txt"), `${text}\n`);

function git(...args: string[]): string {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  return execFileSync("git", [...person, ...args], { cwd, encoding: "utf8" }).trim();
}

const branches = () => git("--git-dir", path.join(root, "there.git"), "branch", "--format=%(refname:short)").split("\n");

const asked = (words: string) => {
  const calls = ctx.daemon.gh.calls().map(({ args }) => args);
  return calls.filter((args) => args.join(" ").startsWith(words));
};

function posted(repository: string, head: string, body = TEXT.body): string[] {
  const fields = [`title=${TEXT.title}`, `head=${head}`, "base=main", ...(body ? [`body=${body}`] : [])];
  return ["api", "-X", "POST", `repos/${repository}/pulls`, ...fields.flatMap((field) => ["-f", field])];
}

/** GitHub knows a pull request for the branch. */
function knows(request: object, repository: object = {}, found: object = {}): void {
  const view = {
    number: 7,
    url: OPENED.html_url,
    title: "Work",
    state: "OPEN",
    baseRefName: "main",
    headRefName: "work",
    headRefOid: "1".repeat(40),
    updatedAt: "2026-01-01T00:00:00Z",
    mergedAt: null,
    mergeable: "MERGEABLE",
    headRepositoryOwner: { login: "team" },
    statusCheckRollup: [],
    ...found,
  };
  const rules = { autoMergeAllowed: true, squashMergeAllowed: true, rebaseMergeAllowed: true, ...repository };
  ctx.daemon.gh.answer(
    { to: "pr view", json: view },
    { to: FACTS, json: { data: { repository: { ...rules, pullRequest: request } } } },
  );
}

const answered = async (answer: Promise<{ requestId: string }>) => {
  const { requestId: _, ...payload } = await answer;
  return payload;
};
const create = (input: { title?: string; body?: string; baseRef?: string }) =>
  answered(ctx.client.checkoutPrCreate(cwd, input));
const refused = (message: string) => ({ cwd, url: null, number: null, error: { code: "UNKNOWN", message } });

test("a pull request is opened for a branch, which goes to origin first", async () => {
  expect(await create({ title: ` ${TEXT.title}\n`, body: ` ${TEXT.body} `, baseRef: "main" })).toEqual({
    cwd,
    url: OPENED.html_url,
    number: 7,
    error: null,
  });
  expect(branches()).toEqual(["main", "work"]);
  expect(git("rev-parse", "--abbrev-ref", "work@{upstream}")).toBe("origin/work");
  expect(asked(POST)).toEqual([posted("team/app", "work")]);
  // Without a base, it is the main branch.
  await create(TEXT);
  expect(asked(POST)[1]).toEqual(posted("team/app", "work"));
}, 60_000);

test("a small model writes what is missing in the text", async () => {
  const providers = [{ provider: "codex", model: "gpt-5.4-mini" }];
  await ctx.client.patchDaemonConfig({ metadataGeneration: { providers } });
  const says = (answer: string) => {
    const pullRequest = { instructions: `respond with exactly: ${answer}` };
    writeFileSync(path.join(cwd, "paseo.json"), JSON.stringify({ metadataGeneration: { pullRequest } }));
  };
  says(JSON.stringify({ title: "Of the model", body: TEXT.body }));
  expect(await create({ title: TEXT.title, body: " " })).toMatchObject({ number: 7, error: null });
  expect(asked(POST)[0]).toEqual(posted("team/app", "work"));
  const [prompt] = ctx.daemon.codex.prompts();
  for (const part of ["file.txt", "-one", "+two"]) expect(prompt).toContain(part);

  says("something else");
  expect(await create({})).toMatchObject({ number: 7, error: null });
  const usual = ["title=Update changes", "body=Automated PR generated by Paseo."];
  expect(asked(POST)[1]).toEqual(expect.arrayContaining(usual));
}, 60_000);

test("the repository that the user chose for gh gets the pull request", async () => {
  const chosen = { to: "repo set-default --view", text: "company/app" };
  ctx.daemon.gh.answer(chosen, { to: "repo view team/app", fails: "not found" });
  await create(TEXT);
  expect(asked(POST)).toEqual([posted("company/app", "team:work")]);
  // The repository only has another owner since.
  const moved = { owner: { login: "Company" }, name: "app", parent: null, defaultBranchRef: null };
  ctx.daemon.gh.answer({ to: "repo view team/app", json: moved });
  await create(TEXT);
  expect(asked(POST)[1]).toEqual(posted("company/app", "work"));
}, 60_000);

test("a worktree's commits go to the branch that it was made from", async () => {
  git("push", "-q", "origin", "main:release");
  const source = { kind: "worktree", cwd, worktreeSlug: "fix", refName: "origin/release" } as const;
  const { workspace } = await ctx.client.createWorkspace({ source });
  cwd = workspace!.workspaceDirectory;
  expect(await create(TEXT)).toMatchObject({ number: 7, error: null });
  await create({ ...TEXT, baseRef: "release" });
  const expected = posted("team/app", "fix").map((arg) => (arg === "base=main" ? "base=release" : arg));
  expect(asked(POST)).toEqual([expected, expected]);
  const other = (await create({ ...TEXT, baseRef: "main" })) as { error: { message: string } };
  expect(other.error.message).toBe("Base ref mismatch: stored refs/remotes/origin/release, requested main");
}, 60_000);

test("no pull request is opened if something is missing", async () => {
  expect(await create({ ...TEXT, baseRef: "refs/tags/v1" })).toEqual(
    refused("No target branch is recorded for base ref refs/tags/v1"),
  );
  git("switch", "-q", "--detach");
  expect(await create(TEXT)).toEqual(refused("Unable to determine head branch for PR"));
  git("switch", "-q", "work");
  expect(branches()).toEqual(["main"]);
  expect(asked(POST)).toEqual([]);

  ctx.daemon.gh.answer({ to: POST, fails: "HTTP 422: A pull request already exists" });
  const failed = (await create(TEXT)) as { error: { message: string } };
  expect(failed.error.message).toContain("GitHub CLI command failed: gh api -X POST repos/team/app/pulls");
  expect(branches()).toEqual(["main", "work"]);

  // The host is still remembered then.
  git("remote", "remove", "origin");
  const push = "Git command failed: git push -u origin refs/heads/work (exit code: 128, signal: none)";
  expect(((await create(TEXT)) as typeof failed).error.message.split("\n")[0]).toBe(push);
  git("remote", "add", "origin", "git@github.com:team/app.git");

  // In a folder that is not part of a repository.
  cwd = root;
  expect(await create(TEXT)).toEqual(refused(`No supported forge remote is configured for ${cwd}`));
  expect(await create({})).toMatchObject({ error: { code: "NOT_GIT_REPO" } });
  git("init", "-q", "alone");
  cwd = path.join(root, "alone");
  const nowhere = refused(`No supported forge remote is configured for ${cwd}`);
  expect(await create(TEXT)).toEqual(nowhere);
  // This also is remembered.
  git("remote", "add", "origin", "git@github.com:team/app.git");
  expect(await create(TEXT)).toEqual(nowhere);
}, 60_000);

test("a pull request is merged only if GitHub says that it is ready", async () => {
  const merge = async (method: "merge" | "squash") => {
    const { error, success } = await ctx.client.checkoutPrMerge(cwd, { method });
    expect(success).toBe(error === null);
    return error?.message ?? null;
  };
  ctx.daemon.gh.answer({ to: "pr view", fails: "no pull requests found" }, { to: "pr list", json: [] });
  expect(await merge("squash")).toBe("Unable to determine current change request number for merge");
  knows({ mergeStateStatus: "BLOCKED" });
  expect(await merge("squash")).toBe("GitHub does not report this pull request as ready for direct merge");
  knows({ mergeStateStatus: "CLEAN" });
  expect(await merge("merge")).toBe("Direct merge is not available because merge is disabled");
  expect(asked("pr merge")).toEqual([]);
  expect(await merge("squash")).toContain("GitHub CLI command failed: gh pr merge 7 --squash");

  ctx.daemon.gh.answer({ to: "pr merge" });
  expect(await merge("squash")).toBeNull();
  expect(asked("pr merge")).toEqual(Array(2).fill(["pr", "merge", "7", "--squash"]));
  const lines = () => ctx.daemon.gh.calls().map(({ args }) => args.slice(0, 2).join(" "));
  // Without a question, the daemon looks at what became of it.
  await vi.waitFor(() => expect(lines().slice(lines().lastIndexOf("pr merge"))).toContain("pr view"), 10_000);
}, 60_000);

test("GitHub can merge a pull request later", async () => {
  ctx.daemon.gh.answer({ to: "pr merge" });
  const done = (enabled: boolean) => ({ cwd, enabled, success: true, error: null });
  const failed = (enabled: boolean, message: string) => ({
    ...done(enabled),
    success: false,
    error: { code: "UNKNOWN", message },
  });
  const later = { enabled: true, method: "rebase" } as const;
  const auto = (input: typeof later | { enabled: false }) => answered(ctx.client.checkoutForgeSetAutoMerge(cwd, input));

  knows({ mergeStateStatus: "BLOCKED", viewerCanEnableAutoMerge: true }, {}, { mergeable: "CONFLICTING" });
  expect(await auto(later)).toEqual(
    failed(true, "Auto-merge is not available because this pull request has conflicts"),
  );
  expect(await auto({ enabled: false })).toEqual(
    failed(false, "Auto-merge is not enabled for this pull request"),
  );
  // An app without a sense of what to say.
  const nothing = { enabled: true, method: undefined } as unknown as typeof later;
  expect(await auto(nothing)).toEqual(failed(true, "mergeMethod is required when enabling auto-merge"));

  knows({ mergeStateStatus: "BLOCKED", viewerCanEnableAutoMerge: true });
  expect(await auto(later)).toEqual(done(true));
  knows({ mergeStateStatus: "BLOCKED", viewerCanDisableAutoMerge: true, autoMergeRequest: { mergeMethod: "REBASE" } });
  // What older apps say.
  expect(await answered(ctx.client.checkoutGithubSetAutoMerge(cwd, { enabled: false }))).toEqual(done(false));
  const merges = [["--auto", "--rebase"], ["--disable-auto"]];
  expect(asked("pr merge")).toEqual(merges.map((more) => ["pr", "merge", "7", ...more]));
}, 60_000);

test("a new pull request is known as soon as it is open, also if GitHub is slow", async () => {
  const none = { to: "pr view", fails: 'no pull requests found for branch "work"' };
  ctx.daemon.gh.answer(none);
  expect(await ctx.client.checkoutPrStatus(cwd)).toMatchObject({ status: null, githubFeaturesEnabled: true });

  knows({});
  const slow = { runs: "sleep 1", after: POST };
  const view = { number: 7, url: OPENED.html_url, title: "Work", state: "OPEN", baseRefName: "main", headRefName: "work" };
  ctx.daemon.gh.answer(none, { to: "pr view", json: { ...view, mergedAt: null, headRepositoryOwner: { login: "team" } }, ...slow });
  expect(await create(TEXT)).toMatchObject({ number: 7, error: null });
  expect(await ctx.client.checkoutPrStatus(cwd)).toMatchObject({ status: { number: 7 } });
}, 60_000);
