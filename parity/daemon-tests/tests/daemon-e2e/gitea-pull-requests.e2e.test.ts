import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const HOST = "gitea.com";
const ADDRESS = `https://${HOST}/team/app.git`;
const PAGE = `https://${HOST}/team/app/pulls/7`;
const LOGINS = "login list -o json";
const VIEW = "pr 7 -o json";
const REPOSITORY = "api -i repos/team/app";
const OPEN = `${REPOSITORY}/pulls?state=open&limit=50&page=`;
const RECENT = `${REPOSITORY}/pulls?state=all&sort=recentupdate&page=1&limit=50`;
const SHA = "1".repeat(40);
const STATUS = `${REPOSITORY}/commits/${SHA}/status`;
const TASKS = `${REPOSITORY}/actions/tasks?limit=50&page=1`;
const RUNS = `${REPOSITORY}/actions/runs?head_sha=${SHA}&limit=50&page=1`;

let ctx: DaemonTestContext;
let root: string;
let cwd: string;
let commit: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "gitea-pull-requests-")));
  cwd = path.join(root, "here");
  mkdirSync(cwd);
  git("init", "-q", "-b", "main");
  git("config", "commit.gpgsign", "false");
  git("commit", "-q", "--allow-empty", "-m", "one");
  commit = git("rev-parse", "HEAD");
  git("remote", "add", "origin", ADDRESS);
  // What is on the host is on this machine.
  const there = path.join(root, "there.git");
  git("init", "-q", "--bare", "-b", "main", there);
  git("config", `url.${there}.insteadOf`, ADDRESS);
  git("push", "-q", "-u", "origin", "main");
  git("switch", "-q", "-c", "work");
}, 60_000);

afterEach(async () => {
  await ctx?.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

function git(...args: string[]): string {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  return execFileSync("git", [...person, ...args], { cwd, encoding: "utf8", stdio: "pipe" }).trim();
}

async function start(tea = true): Promise<void> {
  ctx = await createDaemonTestContext({ gh: true, glab: true, tea });
  const logins = [
    { name: "one", url: `https://${HOST}`, ssh_host: "" },
    { name: "two", url: "https://git.example.com:3000/below", ssh_host: "ssh.example.com" },
  ];
  if (tea) ctx.daemon.tea.answer({ to: LOGINS, json: logins });
}

/** What `tea api -i` prints. */
const response = (status: number, body: unknown, ...headers: string[]) =>
  [`HTTP/1.1 ${status} Something`, "Content-Type: application/json", ...headers, "", JSON.stringify(body)].join("\r\n");

const repository = (owner: string, id: number) => ({
  id,
  owner: { login: owner },
  ssh_url: `git@${HOST}:${owner}/app.git`,
  html_url: `https://${HOST}/${owner}/app`,
});

/** A pull request as the host sends it. */
function sent(more: object = {}) {
  return {
    number: 7,
    html_url: PAGE,
    title: "Work",
    state: "open",
    draft: false,
    merged: false,
    mergeable: true,
    head: { ref: "work", sha: SHA, repo: repository("team", 1) },
    base: { ref: "main", repo: repository("team", 1) },
    ...more,
  };
}

/** The host has these, and none of them has checks. */
function has(...all: object[]): void {
  const isOpen = (one: object) => (one as { state: string }).state === "open";
  ctx.daemon.tea.answer(
    { to: `${OPEN}1`, text: response(200, all.filter(isOpen)) },
    { to: RECENT, json: all },
    { to: REPOSITORY + "/commits", json: {} },
    { to: REPOSITORY + "/actions", json: {} },
  );
}

const asked = (words: string) => {
  const calls = ctx.daemon.tea.calls().map(({ args }) => args);
  return calls.filter((args) => args.join(" ").startsWith(words));
};

const answered = async <T extends { requestId: string }>(answer: Promise<T>) => {
  const { requestId: _, ...payload } = await answer;
  return payload;
};
const status = () => answered(ctx.client.checkoutPrStatus(cwd));
const refresh = () => ctx.client.checkoutRefresh(cwd);

test("a pull request is shown with its checks", async () => {
  await start();
  has(sent());
  const run = (id: number) => `https://${HOST}/team/app/actions/runs/${id}`;
  const statuses = [
    { id: 1, status: "success", context: "elsewhere", target_url: "https://ci.example.com/1" },
    { id: 2, status: "warning", context: "careful" },
    { id: 3, status: "skipped", context: "", target_url: null },
    { id: 4, status: "success", context: "build / a job", target_url: `${run(20)}/jobs/0` },
    { id: 5, status: "pending", context: "held", target_url: `/team/app/actions/runs/21/jobs/0` },
    { id: 6, status: "something", context: "new" },
  ];
  const task = (id: number, state: string, more: object = {}) => ({
    id,
    name: `task ${id}`,
    head_sha: SHA,
    status: state,
    run_number: 9,
    workflow_id: "ci.yml",
    url: run(20),
    ...more,
  });
  const tasks = [
    task(30, "success"),
    task(31, "blocked"),
    task(32, "failure", { run_number: 8 }),
    task(33, "failure", { head_sha: "2".repeat(40), run_number: 10 }),
    { id: 34 },
    task(35, "cancelled", { name: "", workflow_id: "docs.yml", run_number: 3, url: null }),
  ];
  const ends = [{ head: { repo: { id: 2 } }, base: { repo: { id: 1 } } }];
  const runs = [
    { id: 20, run_number: 9, head_sha: SHA, status: "running", need_approval: true },
    { id: 21, run_number: 10, head_sha: SHA, status: "waiting", pull_requests: ends },
  ];
  ctx.daemon.tea.answer(
    { to: STATUS, text: response(200, { state: "failure", statuses }) },
    { to: TASKS, json: { workflow_runs: tasks, total_count: tasks.length } },
    { to: RUNS, json: { workflow_runs: runs, total_count: runs.length } },
  );
  const check = (checkRunId: number, name: string, state: string, more: object = {}) => ({
    checkRunId,
    name,
    status: state,
    url: null,
    ...more,
  });
  const job = (workflowRunId: number, name: string, state: string, more: object = {}) => ({
    workflowRunId,
    name,
    status: state,
    url: run(20),
    ...more,
  });
  expect(await status()).toEqual({
    cwd,
    githubFeaturesEnabled: true,
    authState: "authenticated",
    forge: "gitea",
    error: null,
    status: {
      forge: "gitea",
      projectPath: "team/app",
      number: 7,
      url: PAGE,
      title: "Work",
      state: "open",
      baseRefName: "main",
      headRefName: "work",
      isMerged: false,
      isDraft: false,
      mergeable: "MERGEABLE",
      checks: [
        check(1, "elsewhere", "success", { url: "https://ci.example.com/1" }),
        check(2, "careful", "failure", { traits: ["warning"] }),
        check(3, "status-3", "skipped"),
        check(5, "held", "pending", { url: "/team/app/actions/runs/21/jobs/0", traits: ["action_required"] }),
        check(6, "new", "pending"),
        job(30, "task 30", "success"),
        job(31, "task 31", "pending", { traits: ["action_required"] }),
        job(35, "docs.yml", "cancelled", { url: null }),
      ],
      checksStatus: "failure",
      reviewDecision: null,
      repoOwner: "team",
      repoName: "app",
      forgeSpecific: { forge: "gitea", mergeable: true, hasMerged: false, ciStatus: null },
    },
  });
  expect([ctx.daemon.gh.calls(), ctx.daemon.glab.calls()]).toEqual([[], []]);
}, 60_000);

test("a pull request is shown also if its checks cannot be read", async () => {
  await start();
  has(sent({ draft: undefined, title: "WIP: Work", mergeable: false }));
  ctx.daemon.tea.answer({ to: STATUS, text: response(404, { message: "no" }) }, { to: TASKS, text: "no JSON" });
  const { status: found, error } = await status();
  expect(error).toBeNull();
  expect(found).toMatchObject({ number: 7, isDraft: true, mergeable: "UNKNOWN", checks: [], checksStatus: "none" });
  has(sent({ mergeable: false }));
  await refresh();
  expect((await status()).status).toMatchObject({ isDraft: false, mergeable: "CONFLICTING" });
  has(sent({ mergeable: null }));
  await refresh();
  expect((await status()).status).toMatchObject({ mergeable: "UNKNOWN" });
}, 60_000);

test("an open pull request of the branch counts most, then the one with the commit that is checked out", async () => {
  await start();
  const shows = async (...found: object[]) => {
    has(...found.map((more) => sent(more)));
    await refresh();
    return (await status()).status?.number ?? null;
  };
  const head = (more: object) => ({ head: { ref: "work", sha: SHA, repo: repository("team", 1), ...more } });
  const newest = { number: 1, state: "closed", merged: true };
  const same = { number: 2, state: "closed", ...head({ ref: "other", sha: commit }) };
  // Somebody else can have a branch with the same name.
  const theirs = { number: 4, ...head({ repo: repository("ann", 2) }) };
  expect(await shows(theirs, newest, same, { number: 3 })).toBe(3);
  expect(await shows(theirs, newest, same)).toBe(2);
  expect(await shows(theirs, newest)).toBe(1);
  expect((await status()).status).toMatchObject({ state: "merged", isMerged: true });
  expect(await shows(theirs)).toBeNull();

  // One that is done says nothing about the main branch.
  const about = { to: REPOSITORY, json: { full_name: "team/app", default_branch: "work" } };
  const showsOnMain = async (...found: object[]) => {
    ctx.daemon.tea.answer(about);
    return shows(...found);
  };
  expect(await showsOnMain(newest)).toBeNull();
  expect(await showsOnMain({ number: 3 })).toBe(3);

  // A full page has another one after it.
  const others = Array.from({ length: 50 }, (_, number) => sent({ number: 100 + number, ...head({ ref: "other" }) }));
  has(...others);
  ctx.daemon.tea.answer({ to: `${OPEN}2`, json: [sent({ number: 8 })] });
  await refresh();
  expect((await status()).status?.number).toBe(8);
}, 60_000);

test("clients hear why there is no answer", async () => {
  await start();
  const { tea } = ctx.daemon;
  const none = { cwd, status: null, forge: "gitea", githubFeaturesEnabled: true, authState: "authenticated" };
  tea.answer({ to: OPEN, text: response(502, { message: "no" }) });
  const message = `Gitea CLI command failed: tea ${OPEN}1`;
  expect(await status()).toEqual({ ...none, error: { code: "UNKNOWN", message } });
  tea.answer({ to: OPEN, fails: "Error: 401 Unauthorized" });
  await refresh();
  const signedOut = { githubFeaturesEnabled: false, authState: "unauthenticated", error: null };
  expect(await status()).toEqual({ ...none, ...signedOut });
}, 60_000);

test("a host that is too busy is left alone for a while", async () => {
  await start();
  ctx.daemon.tea.answer({ to: OPEN, text: response(429, {}, "Retry-After: 600") });
  const { status: found, error } = await status();
  expect(found).toBeNull();
  const until = /^Change request polling for gitea\.com is rate-limited until (\S+)$/.exec(error?.message ?? "")?.[1];
  expect(until).toMatch(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
  const wait = Date.parse(until!) - Date.now();
  expect(wait).toBeGreaterThan(500_000);
  expect(wait).toBeLessThanOrEqual(600_000);
  // The daemon asks once where the repository comes from, at any time, and also if the host is too busy.
  const again = () => asked("api").filter((args) => args.join(" ") !== "api repos/team/app");
  const before = again().length;
  has(sent());
  await refresh();
  expect((await status()).error?.message).toContain("rate-limited until");
  expect(again()).toHaveLength(before);
}, 60_000);

test("without tea, clients hear nothing of pull requests", async () => {
  await start(false);
  expect(await status()).toMatchObject({ cwd, status: null, forge: "gitea", githubFeaturesEnabled: false });
}, 60_000);

test.each([
  ["gitea", "git.example.com", 404],
  ["forgejo", "ssh.example.com", 200],
] as const)("a company's own %s is found by the login", async (forge, host, answer) => {
  await start();
  git("remote", "set-url", "origin", `https://${host}/team/app.git`);
  ctx.daemon.gh.answer({ to: "auth token", fails: `no oauth token found for ${host}` });
  ctx.daemon.glab.answer({ to: "auth status", fails: "not signed in" });
  const version = "api --login two -i /api/forgejo/v1/version";
  ctx.daemon.tea.answer({ to: version, text: response(answer, {}) });
  has(sent());
  expect(await status()).toMatchObject({ forge, status: { forge, number: 7, forgeSpecific: { forge: "gitea" } } });
}, 60_000);

test("codeberg.org needs no question", async () => {
  await start();
  git("remote", "set-url", "origin", "https://codeberg.org/team/app.git");
  has(sent());
  expect(await status()).toMatchObject({ forge: "codeberg", status: { number: 7 }, error: null });
  expect(asked("api --login")).toEqual([]);
}, 60_000);

const TEXT = { title: "Greet the world", body: "It was too quiet." };

test("a pull request is opened for a branch, which goes to origin first", async () => {
  await start();
  const create = () => answered(ctx.client.checkoutPrCreate(cwd, { ...TEXT, baseRef: "main" }));
  ctx.daemon.tea.answer({ to: "pr create", text: `\n# #7 Work (open)\n\n${PAGE}\n` });
  expect(await create()).toEqual({ cwd, url: PAGE, number: 7, error: null });
  const flags = ["--title", TEXT.title, "--description", TEXT.body, "--head", "work", "--base", "main"];
  expect(asked("pr create")).toEqual([["pr", "create", ...flags]]);
  expect(git("--git-dir", path.join(root, "there.git"), "branch", "--format=%(refname:short)")).toBe("main\nwork");

  // The error must not show the texts.
  const hidden = "pr create --title <redacted> --description <redacted> --head work --base main";
  ctx.daemon.tea.answer({ to: "pr create", text: "done" });
  const failed = await create();
  expect(failed).toMatchObject({ url: null, error: { message: `Gitea CLI command failed: tea ${hidden}` } });
}, 60_000);

test("a pull request is merged once the host says that it can be", async () => {
  await start();
  ctx.daemon.tea.answer({ to: "pr merge" });
  const merge = async (method: "merge" | "squash" | "rebase") =>
    (await ctx.client.checkoutPrMerge(cwd, { method })).error?.message ?? null;
  const later = async (enabled: boolean) => {
    const input = enabled ? ({ enabled, method: "squash" } as const) : ({ enabled } as const);
    return (await ctx.client.checkoutForgeSetAutoMerge(cwd, input)).error?.message ?? null;
  };
  has(sent({ mergeable: false }));
  expect(await merge("merge")).toBe("Gitea does not report this pull request as ready for direct merge");
  has(sent({ state: "closed", merged: true }));
  expect(await merge("merge")).toBe("This pull request is already merged");
  expect(asked("pr merge")).toEqual([]);
  has(sent());
  expect([await merge("merge"), await merge("squash"), await merge("rebase")]).toEqual([null, null, null]);
  const styles = ["merge", "squash", "rebase"];
  expect(asked("pr merge")).toEqual(styles.map((style) => ["pr", "merge", "7", "--style", style]));
  expect(await later(true)).toBe("enablePullRequestAutoMerge is not supported on Gitea yet");
  expect(await later(false)).toBe("disablePullRequestAutoMerge is not supported on Gitea yet");
}, 60_000);

/** A pull request as `tea pr` prints it. */
const printed = (more: object = {}) => ({
  index: 7,
  url: PAGE,
  title: "Work",
  state: "open",
  base: "main",
  head: "work",
  headSha: SHA,
  ...more,
});
const COMMENTS = "api repos/team/app/issues/7/comments?page=";
const REVIEWS = "api repos/team/app/pulls/7/reviews";
const timeline = (prNumber = 7) =>
  answered(ctx.client.pullRequestTimeline({ cwd, prNumber, repoOwner: "team", repoName: "app" }));

test("the timeline has what people wrote", async () => {
  await start();
  const at = (minute: number) => `2026-01-01T00:0${minute}:00Z`;
  const ann = { login: "ann", html_url: `https://${HOST}/ann`, avatar_url: null };
  const url = (id: number) => `${PAGE}#${id}`;
  const comments = [
    { id: 1, user: ann, body: "one", created_at: at(1), html_url: url(1) },
    { id: 2, user: null, created_at: at(2) },
    { id: 3, type: "label", user: ann, created_at: at(3) },
    { id: 4, type: "comment", user: { full_name: "Lee" }, body: "four", created_at: at(4) },
  ];
  const reviews = [
    { id: 5, user: ann, state: "APPROVED", body: "fine", submitted_at: at(5), html_url: url(5), comments_count: 0 },
    { id: 6, user: ann, state: "REQUEST_CHANGES", updated_at: at(6), comments_count: 2 },
    { id: 7, user: ann, state: "COMMENT", submitted_at: at(7), comments_count: 1 },
  ];
  const remarks = [
    { id: 8, user: ann, body: "eight", pull_request_review_id: 6, created_at: at(8), path: "a.ts", position: 9, resolver: ann },
    { id: 9, user: ann, updated_at: at(9), path: "a.ts", original_position: 3, resolver: null, html_url: url(9) },
    { id: 10, user: ann, path: "b.ts" },
  ];
  ctx.daemon.tea.answer(
    { to: VIEW, json: printed() },
    { to: `${COMMENTS}1&limit=50`, json: comments },
    { to: `${REVIEWS}?page=1&limit=50`, json: reviews },
    { to: `${REVIEWS}/6/comments?page=1&limit=50`, json: remarks },
    { to: `${REVIEWS}/7/comments`, fails: "HTTP 500" },
  );
  const entry = (id: number, more: object = {}) => ({
    kind: "comment",
    id: String(id),
    author: "ann",
    authorUrl: ann.html_url,
    avatarUrl: null,
    body: "",
    createdAt: Date.parse(at(id)),
    url: "",
    ...more,
  });
  const review = (id: number, reviewState: string, more: object = {}) =>
    entry(id, { kind: "review", reviewState, ...more });
  expect(await timeline()).toEqual({
    cwd,
    prNumber: 7,
    items: [
      entry(10, { createdAt: 0, location: { path: "b.ts", threadId: "b.ts#comment-10" } }),
      entry(1, { body: "one", url: url(1) }),
      entry(2, { author: "unknown", authorUrl: null, url: `${PAGE}#issuecomment-2` }),
      entry(4, { author: "Lee", authorUrl: null, body: "four", url: `${PAGE}#issuecomment-4` }),
      review(5, "approved", { body: "fine", url: url(5) }),
      review(6, "changes_requested"),
      review(7, "commented"),
      entry(8, {
        body: "eight",
        reviewId: "6",
        location: { path: "a.ts", line: 9, threadId: "a.ts#pos-9", isResolved: true },
      }),
      entry(9, { url: url(9), location: { path: "a.ts", threadId: "a.ts#pos-3", isResolved: false } }),
    ],
    truncated: false,
    error: null,
    githubFeaturesEnabled: true,
  });

  // One kind is still shown without the other, and after four full pages there is no more.
  const many = Array.from({ length: 50 }, (_, id) => ({ id }));
  ctx.daemon.tea.answer({ to: COMMENTS, json: many }, { to: `${REVIEWS}?`, fails: "HTTP 500" });
  await refresh();
  expect(await timeline()).toMatchObject({ truncated: true, error: null, items: { length: 200 } });
}, 60_000);

test("a timeline that cannot be read says why", async () => {
  await start();
  const cases = [
    ["not_found", "404 Not Found"],
    ["forbidden", "403 Forbidden"],
    ["forbidden", "401 Unauthorized"],
    ["unknown", "HTTP 502"],
  ] as const;
  // Every number is asked for once, because failures count for a while too.
  for (const [place, [kind, message]] of cases.entries()) {
    const number = 11 + place;
    ctx.daemon.tea.answer({ to: `pr ${number} -o json`, fails: message });
    const answer = await timeline(number);
    expect(answer).toMatchObject({ prNumber: number, items: [], error: { kind } });
    const signedOut = "Gitea CLI authentication failed";
    expect(answer.error?.message).toContain(message.startsWith("401") ? signedOut : message);
  }
  ctx.daemon.tea.answer({ to: VIEW, json: printed() }, { to: COMMENTS, fails: "no" }, { to: REVIEWS, fails: "404" });
  expect(await timeline()).toMatchObject({ error: { kind: "unknown" } });
}, 60_000);

test("a check has its details from a status or from a task", async () => {
  await start();
  const about = { cwd, repoOwner: "team", repoName: "app" };
  const details = (fields: object) => answered(ctx.client.checkoutForgeGetCheckDetails({ ...about, ...fields }));
  const status = {
    id: 1,
    status: "warning",
    context: "ci",
    description: "Look at this",
    target_url: "https://ci.example.com/1",
    url: "https://ci.example.com/api/1",
  };
  const task = { id: 30, head_sha: SHA, status: "failure", workflow_id: "ci.yml", url: `https://${HOST}/30` };
  ctx.daemon.tea.answer(
    { to: VIEW, json: printed() },
    { to: `api repos/team/app/commits/${SHA}/status`, json: { statuses: [status] } },
    { to: "api repos/team/app/actions/tasks?limit=50&page=1", json: { workflow_runs: [task], total_count: 1 } },
  );
  const { details: found, error } = await details({ changeRequestNumber: 7, checkRunId: 1 });
  expect(error).toBeNull();
  const nothing = { annotations: [], failedJobs: [], truncated: false };
  expect(found).toMatchObject({
    checkRunId: 1,
    name: "ci",
    status: "warning",
    conclusion: "failure",
    url: status.target_url,
    detailsUrl: status.url,
    output: { title: "ci", summary: "Look at this", text: null },
    ...nothing,
  });
  const expected = {
    checkRunId: 30,
    workflowRunId: 30,
    name: "ci.yml",
    status: "failure",
    conclusion: "failure",
    url: task.url,
    detailsUrl: task.url,
    output: { title: "ci.yml", summary: "ci.yml", text: null },
    ...nothing,
  };
  expect((await details({ changeRequestNumber: 7, workflowRunId: 30 })).details).toMatchObject(expected);
  // Without a number, it is the pull request of the branch.
  const listed = { index: "7", state: "open", title: "Work", url: PAGE, head: "work", base: "main", mergeable: "true" };
  ctx.daemon.tea.answer({ to: "pr list", json: [{ ...listed, index: "9", head: "ann:work" }, listed] });
  expect((await details({ checkRunId: 30 })).details).toMatchObject(expected);

  const failure = async (fields: object) => (await details(fields)).error?.message;
  expect(await failure({ changeRequestNumber: 7, checkRunId: 99 })).toBe("Gitea check 99 was not found");
  expect(await failure({ checkRunId: 1, repoName: undefined })).toBe(
    "Gitea getCheckDetails requires repoOwner and repoName",
  );
}, 60_000);

test("worktrees are made from pull requests, also from a fork", async () => {
  await start();
  git("commit", "-q", "--allow-empty", "-m", "theirs");
  const theirs = git("rev-parse", "HEAD");
  git("push", "-q", "origin", "HEAD:refs/pull/7/head", "HEAD:refs/heads/fix");
  git("switch", "-q", "main");
  const make = async (forge?: string) => {
    const checkoutSource = { kind: "change_request" as const, number: 7, ...(forge && { forge }) };
    const source = { kind: "worktree" as const, cwd, checkoutSource };
    return ctx.client.createWorkspace({ source });
  };
  const setting = (name: string) => git("config", "--default", "", "--get", name);
  const branch = (folder: string) => [git("-C", folder, "branch", "--show-current"), git("-C", folder, "rev-parse", "HEAD")];
  const offers = (head: string, owner: string | null, more: object = {}) => {
    const repo = owner === null ? null : repository(owner, owner === "team" ? 1 : 2);
    const found = sent({ head: { ref: head, sha: theirs, repo }, ...more });
    const shown = owner === "team" ? head : `${owner}:${head}`;
    ctx.daemon.tea.answer({ to: VIEW, json: printed({ head: shown }) }, { to: "api repos/{owner}/{repo}/pulls/7", json: found });
  };
  offers("fix", "team");
  const own = await make("gitea");
  expect(own).toMatchObject({ error: null });
  expect(own.setupSkippedReason).toBeUndefined();
  expect(branch(own.workspace!.workspaceDirectory)).toEqual(["fix", theirs]);
  expect(setting("branch.fix.merge")).toBe("refs/heads/fix");

  offers("fix", "ann");
  const fork = await make();
  expect(fork).toMatchObject({ error: null });
  expect(fork.setupSkippedReason).toBe("Scripts are blocked for PR #7 from ann/app. Run setup to allow them.");
  expect(branch(fork.workspace!.workspaceDirectory)).toEqual(["ann/fix", theirs]);

  // Somebody pushed for a review without a branch, so there is none to follow.
  offers("refs/pull/7/head", "team", { flow: 1 });
  const review = await make();
  expect(review).toMatchObject({ error: null });
  expect(review.setupSkippedReason).toBe("Scripts are blocked for PR #7 from team/app. Run setup to allow them.");
  expect(branch(review.workspace!.workspaceDirectory)).toEqual(["pr-7", theirs]);
  expect(setting("branch.pr-7.remote")).toBe("");

  ctx.daemon.tea.answer({ to: "api repos/{owner}/{repo}/pulls/7", json: { message: "not found" } });
  expect((await make()).error).toContain("Could not read tea response");
  expect((await make("github")).error).toBe("Checkout source is for github, but this workspace resolved to gitea");
}, 60_000);

test("issues and pull requests are found by their titles", async () => {
  await start();
  const search = (query: string, limit?: number) => answered(ctx.client.searchForge({ cwd, query, limit }));
  const at = (minute: number) => `2026-01-01T00:0${minute}:00Z`;
  const issue = (index: number, title: string, minute: number, more: object = {}) => ({
    index: `${index}`,
    state: "open",
    title,
    url: `https://${HOST}/team/app/issues/${index}`,
    updated: at(minute),
    ...more,
  });
  const issues = [issue(1, "Fix this", 1), issue(2, "Prefix", 3, { body: "Text", labels: "bug, ,new" }), issue(3, "No", 4)];
  const request = issue(7, "A FIX", 2, { url: PAGE, head: "ann:work", base: "main" });
  ctx.daemon.tea.answer({ to: "issue list", json: issues }, { to: "pr list", json: [request] });
  const found = (kind: string, one: ReturnType<typeof issue>, more: object = {}) => ({
    kind,
    number: Number(one.index),
    title: one.title,
    url: one.url,
    state: "open",
    body: null,
    labels: [],
    projectPath: "team/app",
    baseRefName: null,
    headRefName: null,
    updatedAt: one.updated,
    forge: "gitea",
    ...more,
  });
  expect(await search(" fix ")).toEqual({
    authState: "authenticated",
    error: null,
    items: [
      found("issue", issues[1]!, { body: "Text", labels: ["bug", "new"] }),
      found("change_request", request, { baseRefName: "main", headRefName: "work" }),
      found("issue", issues[0]!),
    ],
  });
  expect((await search("", 5)).items).toHaveLength(4);
  const fields = "index,state,author,url,title,body";
  const list = (kind: string, more: string) =>
    [kind, "list", "--fields", `${fields},${more}`, "--state", "open", "-o", "json"];
  const [ofIssues, ofRequests] = [
    list("issue", "labels,comments,created,updated"),
    list("pr", "mergeable,base,head,created,updated,labels,comments,ci"),
  ];
  expect(asked("issue list")).toEqual([ofIssues, [...ofIssues, "--limit", "5"]]);
  expect(asked("pr list")).toEqual([ofRequests, [...ofRequests, "--limit", "5"]]);

  // One kind is of no use alone, unless only the sign-in is missing for the other.
  ctx.daemon.tea.answer({ to: "pr list", fails: "HTTP 502" });
  const message = `Gitea CLI command failed: tea ${ofRequests.join(" ")}`;
  expect(await search("fix")).toEqual({ items: [], authState: "error", error: message });
  ctx.daemon.tea.answer({ to: "pr list", fails: "no login" });
  expect((await search("fix")).items).toHaveLength(2);
  ctx.daemon.tea.answer({ to: "issue list", fails: "no login" });
  expect(await search("fix")).toEqual({ items: [], authState: "unauthenticated", error: null });
}, 60_000);
