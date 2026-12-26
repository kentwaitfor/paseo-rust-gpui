import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const HOST = "gitlab.com";
const ADDRESS = `https://${HOST}/team/below/app.git`;
const PAGE = `https://${HOST}/team/below/app/-/merge_requests/7`;
const PROJECT = "api projects/team%2Fbelow%2Fapp";
const SIGN_IN = `auth status --hostname ${HOST}`;
const LIST = "mr list --all --source-branch work --order updated_at --sort desc --per-page 100 -F json";
const VIEW = "mr view 7 -F json";
const PIPELINE = "api projects/11/pipelines/50";

let ctx: DaemonTestContext;
let root: string;
let cwd: string;
let commit: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "merge-requests-")));
  cwd = path.join(root, "here");
  mkdirSync(cwd);
  git("init", "-q", "-b", "main");
  git("config", "commit.gpgsign", "false");
  git("commit", "-q", "--allow-empty", "-m", "one");
  commit = git("rev-parse", "HEAD");
  git("remote", "add", "origin", ADDRESS);
  // What is on GitLab is on this machine.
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

async function start(glab = true): Promise<void> {
  ctx = await createDaemonTestContext({ gh: true, glab });
  if (glab) ctx.daemon.glab.answer({ to: SIGN_IN });
}

/** A merge request as `glab` prints it. */
function printed(more: object = {}) {
  return {
    iid: 7,
    title: "Work",
    web_url: PAGE,
    state: "opened",
    source_branch: "work",
    target_branch: "main",
    sha: "1".repeat(40),
    source_project_id: 11,
    target_project_id: 11,
    draft: false,
    has_conflicts: false,
    blocking_discussions_resolved: true,
    merge_when_pipeline_succeeds: false,
    merged_at: null,
    detailed_merge_status: "mergeable",
    merge_status: "can_be_merged",
    references: { full: "team/below/app!7" },
    head_pipeline: null,
    ...more,
  };
}

function knows(more: object = {}): void {
  const one = printed(more);
  ctx.daemon.glab.answer({ to: LIST, json: [one] }, { to: VIEW, json: one });
}

const withPipeline = (status: string) => ({
  head_pipeline: { id: 50, project_id: 11, status, web_url: `https://${HOST}/p/50` },
});

/** A pipeline with a job of every kind. */
function hasJobs(status: string): void {
  const job = (id: number, stage: string, state: string, more: object = {}) => ({
    id,
    name: `job ${id}`,
    stage,
    status: state,
    web_url: `https://${HOST}/j/${id}`,
    duration: 1.5,
    ...more,
  });
  const jobs = [
    job(4, "deploy", "manual", { allow_failure: false }),
    job(5, "deploy", "manual", { allow_failure: true, duration: null, web_url: null }),
    job(3, "test", "failed", { allow_failure: true }),
    job(2, "test", "running"),
    job(1, "build", "success"),
  ];
  const pipeline = { id: 50, status, ref: "refs/merge-requests/7/head", sha: "abc", web_url: `https://${HOST}/p/50` };
  ctx.daemon.glab.answer(
    { to: PIPELINE, json: pipeline },
    { to: `${PIPELINE}/jobs?per_page=100&page=1`, json: jobs },
  );
}

const asked = (words: string) => {
  const calls = ctx.daemon.glab.calls().map(({ args }) => args);
  return calls.filter((args) => args.join(" ").startsWith(words));
};

const answered = async <T extends { requestId: string }>(answer: Promise<T>) => {
  const { requestId: _, ...payload } = await answer;
  return payload;
};
const status = () => answered(ctx.client.checkoutPrStatus(cwd));
const refresh = () => ctx.client.checkoutRefresh(cwd);

test("a merge request is shown with its pipeline and approvals", async () => {
  await start();
  knows({ ...withPipeline("running"), approvals_required: 9 });
  hasJobs("manual");
  const approvals = { approvals_required: 2, approvals_left: 1, approved_by: [{ user: {} }] };
  ctx.daemon.glab.answer({ to: `${PROJECT}/merge_requests/7/approvals`, json: approvals });
  expect(await status()).toEqual({
    cwd,
    githubFeaturesEnabled: true,
    authState: "authenticated",
    forge: "gitlab",
    error: null,
    status: {
      forge: "gitlab",
      projectPath: "team/below/app",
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
        { checkRunId: 1, name: "job 1", status: "success", url: `https://${HOST}/j/1`, workflow: "build" },
        { checkRunId: 2, name: "job 2", status: "pending", url: `https://${HOST}/j/2`, workflow: "test" },
        { checkRunId: 3, name: "job 3", status: "success", url: `https://${HOST}/j/3`, workflow: "test", traits: ["warning"] },
        {
          checkRunId: 4,
          name: "job 4",
          status: "pending",
          url: `https://${HOST}/j/4`,
          workflow: "deploy",
          traits: ["manual", "action_required"],
        },
        { checkRunId: 5, name: "job 5", status: "skipped", url: null, workflow: "deploy", traits: ["manual"] },
      ],
      checksStatus: "pending",
      reviewDecision: null,
      repoOwner: "team",
      repoName: "app",
      forgeSpecific: {
        forge: "gitlab",
        detailedMergeStatus: "mergeable",
        mergeStatus: "can_be_merged",
        hasConflicts: false,
        blockingDiscussionsResolved: true,
        approvalsRequired: 2,
        approvalsGiven: 1,
        pipelineStatus: "running",
        pipelineId: 50,
        pipelineUrl: `https://${HOST}/p/50`,
        mergeWhenPipelineSucceeds: false,
      },
    },
  });
  expect(ctx.daemon.gh.calls()).toEqual([]);
}, 60_000);

test("what cannot be read of a merge request is left out", async () => {
  await start();
  const { references: _, ...unnamed } = printed({
    detailed_merge_status: undefined,
    has_conflicts: true,
    draft: undefined,
    work_in_progress: true,
    ...withPipeline("success"),
  });
  // Both daemons ask for the pipeline and its jobs at once. If both fail, one may be stopped before it is noted.
  const jobs = "api projects/11/pipelines/50/jobs?per_page=100&page=1";
  ctx.daemon.glab.answer({ to: LIST, json: [unnamed] }, { to: VIEW, json: unnamed }, { to: jobs, json: [] });
  const { status: found, error } = await status();
  expect(error).toBeNull();
  expect(found).toMatchObject({ isDraft: true, mergeable: "CONFLICTING", checks: [], checksStatus: "success" });
  expect(found).not.toHaveProperty("projectPath");
  expect(found).toMatchObject({ forgeSpecific: { detailedMergeStatus: null, approvalsRequired: 0 } });
  expect(asked("api projects")).toEqual(
    expect.arrayContaining([["api", "projects/11/pipelines/50"]]),
  );
}, 60_000);

test("an open merge request counts most, then the one with the commit that is checked out", async () => {
  await start();
  const shows = async (...found: object[]) => {
    ctx.daemon.glab.answer({ to: LIST, json: found.map((more) => printed(more)) });
    await refresh();
    return (await status()).status?.number ?? null;
  };
  for (const iid of [1, 2, 3]) {
    const state = iid === 3 ? "opened" : "merged";
    ctx.daemon.glab.answer({ to: `mr view ${iid} -F json`, json: printed({ iid, state }) });
  }
  const [newest, same] = [{ iid: 1, state: "merged" }, { iid: 2, state: "closed", sha: commit }];
  expect(await shows(newest, same, { iid: 3 })).toBe(3);
  expect(await shows(newest, same)).toBe(2);
  expect(await shows(newest)).toBe(1);
  expect(await shows({ iid: 1, source_branch: "work-2" })).toBeNull();
  expect(await shows()).toBeNull();

  // One that is done says nothing about the main branch.
  ctx.daemon.glab.answer({ to: PROJECT, json: { path_with_namespace: "team/below/app", default_branch: "work" } });
  expect(await shows(newest)).toBeNull();
  expect(await shows({ iid: 3 })).toBe(3);
}, 60_000);

test("clients hear why there is no answer", async () => {
  await start();
  const { glab } = ctx.daemon;
  const none = { cwd, status: null, forge: "gitlab", githubFeaturesEnabled: true, authState: "authenticated" };
  glab.answer({ to: LIST, fails: "HTTP 502" });
  const message = `GitLab CLI command failed: glab ${LIST}`;
  expect(await status()).toEqual({ ...none, error: { code: "UNKNOWN", message } });
  // Nobody asks about the sign-in at gitlab.com before it is needed.
  glab.answer({ to: LIST, fails: "GET https://example.com: 401 Unauthorized" });
  await refresh();
  const signedOut = { githubFeaturesEnabled: false, authState: "unauthenticated", error: null };
  expect(await status()).toEqual({ ...none, ...signedOut });
  glab.answer({ to: LIST, json: [printed()] }, { to: VIEW, fails: "no open merge request available" });
  await refresh();
  expect(await status()).toEqual({ ...none, error: null });
}, 60_000);

test("without glab, clients hear nothing of merge requests", async () => {
  await start(false);
  expect(await status()).toMatchObject({ cwd, status: null, forge: "gitlab", githubFeaturesEnabled: false });
}, 60_000);

test("a company's own GitLab is found by the sign-in", async () => {
  await start();
  const host = "git.example.com";
  git("remote", "set-url", "origin", `https://${host}/team/below/app.git`);
  ctx.daemon.gh.answer({ to: "auth token", fails: `no oauth token found for ${host}` });
  ctx.daemon.glab.answer({ to: `auth status --hostname ${host}` });
  knows();
  expect(await status()).toMatchObject({ forge: "gitlab", status: { number: 7 }, error: null });
}, 60_000);

const TEXT = { title: "Greet the world", body: "It was too quiet." };

test("a merge request is opened for a branch, which goes to origin first", async () => {
  await start();
  const create = () => answered(ctx.client.checkoutPrCreate(cwd, { ...TEXT, baseRef: "main" }));
  ctx.daemon.glab.answer({ to: "mr create", text: `\nCreating merge request for work into main\n\n!7 Work (work)\n ${PAGE}\n` });
  expect(await create()).toEqual({ cwd, url: PAGE, number: 7, error: null });
  const flags = ["--title", TEXT.title, "--description", TEXT.body, "--source-branch", "work", "--target-branch", "main"];
  expect(asked("mr create")).toEqual([["mr", "create", ...flags, "--yes"]]);
  expect(git("--git-dir", path.join(root, "there.git"), "branch", "--format=%(refname:short)")).toBe("main\nwork");

  ctx.daemon.glab.answer({ to: "mr create", text: "done" });
  expect(await create()).toMatchObject({
    url: null,
    error: { message: "GitLab merge request was created but no URL was returned by glab" },
  });
}, 60_000);

test("a merge request is merged now or once its pipeline is done", async () => {
  await start();
  ctx.daemon.glab.answer({ to: "mr merge" }, { to: "api --method POST" });
  const merge = async (method: "merge" | "squash" | "rebase") =>
    (await ctx.client.checkoutPrMerge(cwd, { method })).error?.message ?? null;
  const later = async (enabled: boolean) => {
    const input = enabled ? ({ enabled, method: "squash" } as const) : ({ enabled } as const);
    return (await ctx.client.checkoutForgeSetAutoMerge(cwd, input)).error?.message ?? null;
  };
  knows({ detailed_merge_status: "not_approved", ...withPipeline("success") });
  expect(await merge("merge")).toBe("GitLab does not report this merge request as ready for direct merge");
  expect(await later(true)).toBe(
    "GitLab auto-merge requires an in-progress pipeline; without one the merge would run immediately",
  );
  expect(asked("mr merge")).toEqual([]);
  knows({ ...withPipeline("running") });
  expect([await merge("merge"), await merge("squash"), await merge("rebase"), await later(true)]).toEqual(
    Array(4).fill(null),
  );
  const usual = (when: string, ...more: string[]) => ["mr", "merge", "7", when, "--yes", ...more];
  expect(asked("mr merge")).toEqual([
    usual("--auto-merge=false"),
    usual("--auto-merge=false", "--squash"),
    usual("--auto-merge=false", "--rebase"),
    usual("--auto-merge", "--squash"),
  ]);
  knows({ merge_when_pipeline_succeeds: true, ...withPipeline("running") });
  expect(await later(true)).toBe("Auto-merge is already enabled for this merge request");
  expect(await later(false)).toBeNull();
  const undo = "projects/:fullpath/merge_requests/7/cancel_merge_when_pipeline_succeeds";
  expect(asked("api --method")).toEqual([["api", "--method", "POST", undo]]);
}, 60_000);

const DISCUSSIONS = `${PROJECT}/merge_requests/7/discussions?per_page=100`;
const timeline = (prNumber = 7) =>
  answered(ctx.client.pullRequestTimeline({ cwd, prNumber, repoOwner: "team", repoName: "app" }));

test("the timeline has what people wrote, with its conversations", async () => {
  await start();
  knows();
  const at = (minute: number) => `2026-01-01T00:0${minute}:00Z`;
  const ann = { username: "ann", name: "Ann", web_url: `https://${HOST}/ann`, avatar_url: null };
  const note = (id: number, more: object = {}) => ({
    id,
    body: `note ${id}`,
    author: ann,
    created_at: at(id),
    system: false,
    resolvable: false,
    ...more,
  });
  const position = {
    new_path: "src/a.ts",
    old_path: "src/a.ts",
    new_line: 9,
    old_line: null,
    line_range: { start: { new_line: 7, old_line: null } },
  };
  const discussions = [
    { id: "alone", individual_note: true, notes: [note(3, { author: null, body: null })] },
    { id: "system", individual_note: true, notes: [note(4, { system: true })] },
    {
      id: "lines",
      individual_note: false,
      notes: [note(1, { position, resolvable: true, resolved: true }), note(5, { position: { new_path: "", old_path: null } })],
    },
    { id: "open", individual_note: false, notes: [note(2, { resolvable: true, author: { name: "Lee" } })] },
    { id: "older", notes: [note(6), note(7)] },
    { id: "older alone", notes: [note(8, { position: { old_path: "b.ts", old_line: 3 } })] },
  ];
  ctx.daemon.glab.answer({ to: DISCUSSIONS, json: discussions });
  const entry = (id: number, more: object = {}) => ({
    kind: "comment",
    id: String(id),
    author: "ann",
    authorUrl: ann.web_url,
    avatarUrl: null,
    body: `note ${id}`,
    createdAt: Date.parse(at(id)),
    url: `${PAGE}#note_${id}`,
    ...more,
  });
  const lines = { path: "src/a.ts", line: 9, startLine: 7, threadId: "lines", isResolved: true };
  expect(await timeline()).toEqual({
    cwd,
    prNumber: 7,
    items: [
      entry(1, { threadId: "lines", location: lines }),
      entry(2, { threadId: "open", threadIsResolved: false, author: "Lee", authorUrl: null }),
      entry(3, { author: "unknown", authorUrl: null, body: "" }),
      entry(5, { threadId: "lines" }),
      entry(6, { threadId: "older" }),
      entry(7, { threadId: "older" }),
      entry(8, { location: { path: "b.ts", line: 3, threadId: "older alone" } }),
    ],
    truncated: false,
    error: null,
    githubFeaturesEnabled: true,
  });

  // Only a full page can have more after it.
  const many = Array.from({ length: 100 }, (_, id) => ({ id: `${id}`, notes: [note(1)] }));
  const next = `${PROJECT}/merge_requests/7/discussions?per_page=1&page=101`;
  ctx.daemon.glab.answer({ to: DISCUSSIONS, json: many }, { to: next, json: [] });
  await refresh();
  expect((await timeline()).truncated).toBe(false);
  ctx.daemon.glab.answer({ to: next, json: [many[0]] });
  await refresh();
  expect(await timeline()).toMatchObject({ truncated: true, items: { length: 100 } });
}, 60_000);

test("a timeline that cannot be read says why", async () => {
  await start();
  const cases = [
    ["not_found", "GET https://example.com: 404 Not Found"],
    ["forbidden", "403 Forbidden"],
    ["forbidden", "401 Unauthorized"],
    ["unknown", "HTTP 502"],
  ] as const;
  // Every number is asked for once, because failures count for a while too.
  for (const [place, [kind, message]] of cases.entries()) {
    const number = 11 + place;
    ctx.daemon.glab.answer({ to: `mr view ${number} -F json`, fails: message });
    const answer = await timeline(number);
    expect(answer).toMatchObject({ prNumber: number, items: [], error: { kind } });
    expect(answer.error?.message).toContain(message);
  }
  ctx.daemon.glab.answer({ to: VIEW, json: printed({ references: null }) });
  expect(await timeline()).toMatchObject({
    error: { kind: "not_found", message: "GitLab merge request project path is unavailable" },
  });
}, 60_000);

test("the details of a check are the stages of the pipeline", async () => {
  await start();
  const details = (fields: object) => answered(ctx.client.checkoutForgeGetCheckDetails({ cwd, ...fields }));
  knows(withPipeline("failed"));
  hasJobs("running");
  const { details: found, error } = await details({ changeRequestNumber: 7, checkRunId: 2 });
  expect(error).toBeNull();
  const job = (id: number, state: string, allowFailure = false, more: object = {}) => ({
    id,
    name: `job ${id}`,
    status: state,
    url: `https://${HOST}/j/${id}`,
    allowFailure,
    durationSeconds: 1.5,
    ...more,
  });
  expect(found).toMatchObject({
    checkRunId: 50,
    workflowRunId: null,
    name: "Pipeline (refs/merge-requests/7/head)",
    status: null,
    conclusion: null,
    output: null,
    annotations: [],
    failedJobs: [],
    truncated: false,
  });
  expect(found?.pipeline).toMatchObject({ id: 50, status: "running" });
  const stages = found?.pipeline?.stages.map(({ name, status, jobs }) => [name, status, jobs.map(({ id }) => id)]);
  expect(stages).toEqual([
    ["build", "success", [1]],
    ["test", "running", [2, 3]],
    ["deploy", "manual", [4, 5]],
  ]);
  expect(found?.pipeline?.stages[0]?.jobs[0]).toMatchObject(job(1, "success"));

  ctx.daemon.glab.answer(
    { to: "api projects/:fullpath/pipelines/51", json: { id: 51, status: "success" } },
    { to: "api projects/:fullpath/pipelines/51/jobs", json: [] },
  );
  const own = await details({ checkRunId: 51 });
  expect(own.details).toMatchObject({ checkRunId: 51, name: "Pipeline #51", pipeline: { stages: [] } });
  knows();
  await refresh();
  expect(await details({ changeRequestNumber: 7, checkRunId: 2 })).toMatchObject({
    success: false,
    error: { message: "No pipeline found for merge request !7" },
  });
}, 60_000);

test("worktrees are made from merge requests, also from a fork", async () => {
  await start();
  git("commit", "-q", "--allow-empty", "-m", "theirs");
  const theirs = git("rev-parse", "HEAD");
  git("push", "-q", "origin", "HEAD:refs/merge-requests/7/head", "HEAD:refs/heads/fix");
  git("switch", "-q", "main");
  const make = async (forge?: string) => {
    const checkoutSource = { kind: "change_request" as const, number: 7, ...(forge && { forge }) };
    const source = { kind: "worktree" as const, cwd, checkoutSource };
    return ctx.client.createWorkspace({ source });
  };
  const branch = (folder: string) => [git("-C", folder, "branch", "--show-current"), git("-C", folder, "rev-parse", "HEAD")];
  ctx.daemon.glab.answer({ to: VIEW, json: printed({ source_branch: "fix" }) });
  const own = await make("gitlab");
  expect(own).toMatchObject({ error: null });
  expect(own.setupSkippedReason).toBeUndefined();
  expect(branch(own.workspace!.workspaceDirectory)).toEqual(["fix", theirs]);

  ctx.daemon.glab.answer({ to: VIEW, json: printed({ source_branch: "fix", source_project_id: 12 }) });
  const fork = await make();
  expect(fork).toMatchObject({ error: null });
  expect(fork.setupSkippedReason).toBe("Scripts are blocked for MR #7 from unknown repository. Run setup to allow them.");
  expect(branch(fork.workspace!.workspaceDirectory)).toEqual(["fix-1", theirs]);

  ctx.daemon.glab.answer({ to: VIEW, json: printed({ source_project_id: null }) });
  expect((await make()).error).toBe(
    "Cannot tell whether merge request !7 comes from a fork: glab returned no source or target project id",
  );
  expect((await make("github")).error).toBe("Checkout source is for github, but this workspace resolved to gitlab");
}, 60_000);

test("issues and merge requests are found together, the number that was asked for first", async () => {
  await start();
  const search = async (query: string, limit?: number) => {
    const { items, ...rest } = await answered(ctx.client.searchForge({ cwd, query, limit }));
    return { ...rest, items: items as unknown as { kind: string; number: number }[] };
  };
  const numbers = async (...args: Parameters<typeof search>) =>
    (await search(...args)).items.map(({ number }) => number);
  const at = (minute: number) => `2026-01-01T00:0${minute}:00Z`;
  const issue = (iid: number, minute: number, more: object = {}) => ({
    iid,
    title: `Issue ${iid}`,
    web_url: `https://${HOST}/i/${iid}`,
    state: "opened",
    updated_at: at(minute),
    ...more,
  });
  const issues = [issue(3, 3, { description: "Text", labels: ["bug"], references: { full: "team/below/app#3" } })];
  const request = printed({ references: null, updated_at: at(4), description: null });
  ctx.daemon.glab.answer({ to: "issue list", json: issues }, { to: "mr list", json: [request] });
  const labels: string[] = [];
  expect(await search(" fix ")).toEqual({
    authState: "authenticated",
    error: null,
    items: [
      {
        kind: "change_request",
        number: 7,
        title: "Work",
        url: PAGE,
        state: "open",
        body: null,
        labels,
        baseRefName: "main",
        headRefName: "work",
        updatedAt: at(4),
        forge: "gitlab",
      },
      {
        kind: "issue",
        number: 3,
        title: "Issue 3",
        url: `https://${HOST}/i/3`,
        state: "opened",
        body: "Text",
        labels: ["bug"],
        projectPath: "team/below/app",
        baseRefName: null,
        headRefName: null,
        updatedAt: at(3),
        forge: "gitlab",
      },
    ],
  });
  expect(asked("issue list")).toEqual([["issue", "list", "-O", "json", "--search", "fix"]]);
  expect(asked("mr list")).toEqual([["mr", "list", "-F", "json", "--search", "fix"]]);
  expect(await numbers("", 5)).toEqual([7, 3]);
  expect(asked("mr list").at(-1)).toEqual(["mr", "list", "-F", "json", "-P", "5"]);

  const byNumber = (kind: string, json: unknown) => ({ to: `api projects/:id/${kind}?state=opened&iids[]=3`, json });
  ctx.daemon.glab.answer(byNumber("issues", issues), byNumber("merge_requests", []));
  expect(await numbers("3")).toEqual([3, 7]);
  ctx.daemon.glab.answer({ to: "issue list", json: [issue(8, 9), issue(3, 3)] });
  expect(await numbers("3", 2)).toEqual([3, 8, 7]);
  expect(await numbers("3", 1)).toEqual([3, 7]);

  // One kind is of no use alone, unless only the sign-in is missing for the other.
  ctx.daemon.glab.answer({ to: "issue list", fails: "HTTP 502" });
  expect(await search("fix")).toEqual({
    items: [],
    authState: "error",
    error: "GitLab CLI command failed: glab issue list -O json --search fix",
  });
  ctx.daemon.glab.answer({ to: "issue list", fails: "401 Unauthorized" });
  expect(await numbers("fix")).toEqual([7]);
  ctx.daemon.glab.answer({ to: "mr list", fails: "401 Unauthorized" });
  expect(await search("fix")).toEqual({ items: [], authState: "unauthenticated", error: null });
}, 60_000);
