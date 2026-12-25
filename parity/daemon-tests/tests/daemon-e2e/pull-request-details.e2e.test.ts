import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const SIGN_IN = "api --hostname github.com --silent user";
const TIMELINE = "api graphql -f query=\nquery PullRequestTimeline(";
const PAGE = "https://github.com/team/app/pull/7";
const at = (minute: number) => `2026-01-01T00:0${minute}:00Z`;
const time = (minute: number) => Date.parse(at(minute));

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "pull-request-details-")));
  cwd = path.join(root, "here");
  mkdirSync(cwd);
  const git = (...args: string[]) => execFileSync("git", args, { cwd });
  git("init", "-q", "-b", "main");
  git("remote", "add", "origin", "git@github.com:team/app.git");
  ctx = await createDaemonTestContext({ gh: true });
  ctx.daemon.gh.answer({ to: SIGN_IN });
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

const asked = (words: string) => {
  const calls = ctx.daemon.gh.calls().map(({ args }) => args);
  return calls.filter((args) => args.join(" ").startsWith(words));
};

async function timeline(input: { cwd?: string; prNumber?: number; repoOwner?: string } = {}) {
  const usual = { cwd, prNumber: 7, repoOwner: "team", repoName: "app" };
  const { requestId: _, ...payload } = await ctx.client.pullRequestTimeline({ ...usual, ...input });
  return payload;
}

/** What the timeline is without any entry. */
const nothing = (kind: string, message: string) => ({
  cwd,
  prNumber: 7,
  items: [],
  truncated: false,
  error: { kind, message },
  githubFeaturesEnabled: true,
});

function holds(pullRequest: object | null): void {
  ctx.daemon.gh.answer({ to: TIMELINE, json: { data: { repository: { pullRequest } } } });
}

const ann = { login: "ann", url: "https://github.com/ann", avatarUrl: "https://example.com/ann.png" };
const byAnn = { author: "ann", authorUrl: ann.url, avatarUrl: ann.avatarUrl };
const byNobody = { author: "unknown", authorUrl: null, avatarUrl: null };
const comment = (id: string, minute: number, more: object = {}) => ({
  id,
  body: id,
  bodyHTML: "",
  url: `${PAGE}#${id}`,
  createdAt: at(minute),
  author: ann,
  ...more,
});

test("the timeline has the reviews and comments in their order", async () => {
  const review = (id: string, minute: number, state: string, body: string) => {
    const { createdAt, ...rest } = comment(id, minute, { body });
    return { ...rest, submittedAt: createdAt, state };
  };
  const picture = "https://private-user-images.githubusercontent.com/1/a.png?jwt=x&y=1";
  holds({
    number: 7,
    reviews: {
      nodes: [
        review("yes", 5, "APPROVED", ""),
        review("no", 2, "CHANGES_REQUESTED", "Not yet"),
        review("dismissed", 3, "DISMISSED", "Never mind"),
        review("silent", 1, "DISMISSED", " "),
      ],
      pageInfo: { hasNextPage: false },
    },
    comments: {
      nodes: [
        comment("picture", 4, {
          body: "![a](https://github.com/user-attachments/assets/a)",
          bodyHTML: `<img src="${picture.replace("&", "&amp;")}">`,
          author: null,
        }),
        comment("on a line", 1),
        comment("b", 6),
        comment("a", 6),
      ],
      pageInfo: { hasNextPage: false },
    },
    reviewThreads: {
      nodes: [
        {
          id: "thread",
          path: "src/a.ts",
          line: 9,
          startLine: 7,
          isResolved: true,
          isOutdated: false,
          comments: {
            nodes: [
              comment("on a line", 1, { pullRequestReview: { id: "no" } }),
              comment("reply", 7, { pullRequestReview: null }),
            ],
            pageInfo: { hasNextPage: true },
          },
        },
      ],
      pageInfo: { hasNextPage: false },
    },
  });

  const entry = (id: string, minute: number, more: object) => ({
    id,
    body: id,
    url: `${PAGE}#${id}`,
    createdAt: time(minute),
    ...byAnn,
    ...more,
  });
  const shownReview = (id: string, minute: number, reviewState: string, body: string) =>
    entry(id, minute, { kind: "review", reviewState, body });
  const location = {
    path: "src/a.ts",
    line: 9,
    startLine: 7,
    threadId: "thread",
    isResolved: true,
    isOutdated: false,
  };
  expect(await timeline()).toEqual({
    cwd,
    prNumber: 7,
    items: [
      entry("on a line", 1, { kind: "comment", reviewId: "no", location }),
      shownReview("no", 2, "changes_requested", "Not yet"),
      shownReview("dismissed", 3, "commented", "Never mind"),
      entry("picture", 4, { kind: "comment", body: `![a](${picture})`, ...byNobody }),
      shownReview("yes", 5, "approved", ""),
      entry("a", 6, { kind: "comment" }),
      entry("b", 6, { kind: "comment" }),
      entry("reply", 7, { kind: "comment", location }),
    ],
    truncated: true,
    error: null,
    githubFeaturesEnabled: true,
  });
  const [question] = asked(TIMELINE);
  expect(question?.slice(4)).toEqual(["-F", "owner=team", "-F", "name=app", "-F", "number=7"]);
}, 60_000);

test("a timeline counts for a while, until somebody asks for the newest state", async () => {
  holds({ number: 7, comments: { nodes: [comment("one", 1)] } });
  const ids = async (prNumber = 7) => (await timeline({ prNumber })).items.map(({ id }) => id);
  expect(await ids()).toEqual(["one"]);
  holds({ number: 7, comments: { nodes: [comment("two", 1)] } });
  expect(await ids()).toEqual(["one"]);
  expect(await ids(8)).toEqual(["two"]);
  await ctx.client.checkoutRefresh(cwd);
  expect(await ids()).toEqual(["two"]);
}, 60_000);

test("a timeline that cannot be read says why", async () => {
  const invalid = nothing("unknown", "Pull request timeline request has invalid PR identity");
  expect(await timeline({ repoOwner: "a team" })).toEqual(invalid);
  expect(await timeline({ prNumber: 0 })).toEqual({ ...invalid, prNumber: 0 });

  // Every number is asked for once, because failures count for a while too.
  const cases = [
    ["not_found", "Could not resolve to a PullRequest with the number of 7."],
    ["forbidden", "HTTP 403: Resource not accessible by personal access token"],
    ["unknown", "HTTP 502: Bad Gateway"],
  ] as const;
  for (const [place, [kind, message]] of cases.entries()) {
    ctx.daemon.gh.answer({ to: TIMELINE, fails: message });
    const prNumber = 11 + place;
    expect(await timeline({ prNumber })).toEqual({ ...nothing(kind, `${message}\n`), prNumber });
  }
  holds(null);
  expect(await timeline()).toEqual(nothing("not_found", "Pull request not found"));
}, 60_000);

test("there is no timeline without a code host or a sign-in", async () => {
  const off = (message: string, authState: string) => ({
    ...nothing("unknown", message),
    githubFeaturesEnabled: false,
    authState,
  });
  expect(await timeline({ cwd: root })).toEqual({
    ...off("No supported forge remote is configured for this workspace", "no_remote"),
    cwd: root,
  });
  ctx.daemon.gh.answer({ to: SIGN_IN, fails: "To get started with GitHub CLI, please run:  gh auth login" });
  const signedOut = off("GitHub CLI is unavailable or not authenticated", "unauthenticated");
  expect(await timeline()).toEqual(signedOut);
  expect(asked(TIMELINE)).toEqual([]);
}, 60_000);

const CHECK = "api repos/team/app/check-runs/3";
const JOBS = "api repos/team/app/actions/runs/5/jobs?per_page=100";
const LOG = (job: number) => `api repos/team/app/actions/jobs/${job}/logs`;
const FIELDS = { repoOwner: "team", repoName: "app", checkRunId: 3 };

const run = {
  id: 3,
  name: "tests",
  status: "completed",
  conclusion: "failure",
  html_url: "https://github.com/team/app/runs/3",
  details_url: "https://example.com/3",
  output: { title: "Failed", summary: "1 of 2", text: null },
  check_suite: { workflow_run: { id: 5 } },
};
const shown = {
  checkRunId: 3,
  workflowRunId: 5,
  name: "tests",
  status: "completed",
  conclusion: "failure",
  url: run.html_url,
  detailsUrl: run.details_url,
  output: run.output,
  annotations: [],
  failedJobs: [],
  truncated: false,
};
const job = (id: number, conclusion: string) => ({
  id,
  name: `job ${id}`,
  status: "completed",
  conclusion,
  html_url: `https://github.com/team/app/runs/5/job/${id}`,
  completed_at: at(id),
});
const shownJob = (id: number, log: object) => {
  const { html_url: url, completed_at: _, id: jobId, ...rest } = job(id, "failure");
  return { ...rest, jobId, url, ...log };
};

async function details(fields: object = FIELDS) {
  const { requestId: _, ...payload } = await ctx.client.checkoutForgeGetCheckDetails({ cwd, ...fields });
  return payload;
}

test("the details of a check have its remarks and the ends of the logs of its failed jobs", async () => {
  const remark = { path: "a.ts", start_line: 1, end_line: 2, annotation_level: "failure", message: "No" };
  const lines = Array.from({ length: 250 }, (_, line) => `line ${line}`);
  ctx.daemon.gh.answer(
    { to: CHECK, json: run },
    { to: `${CHECK}/annotations?per_page=20`, json: [{ ...remark, title: "Type", raw_details: "" }] },
    { to: JOBS, json: { jobs: [job(1, "success"), job(2, "failure"), job(4, "failure"), job(6, "failure")] } },
    { to: LOG(2), text: "one\ntwo\n" },
    { to: LOG(4), text: `${lines.join("\n")}\n` },
    { to: LOG(6), fails: "HTTP 410: Gone" },
  );
  const answer = await details();
  expect(answer).toMatchObject({ cwd, success: true, error: null });
  const { failedJobs, ...rest } = answer.details!;
  const { failedJobs: _, ...expected } = shown;
  const annotation = { path: "a.ts", startLine: 1, endLine: 2, annotationLevel: "failure", message: "No", title: "Type" };
  expect(rest).toEqual({ ...expected, annotations: [annotation], truncated: true });
  expect(failedJobs[0]).toMatchObject(shownJob(2, { logTruncated: false }));
  expect(failedJobs[0]?.logTail?.trim()).toBe("one\ntwo");
  expect(failedJobs[1]).toMatchObject(shownJob(4, { logTruncated: true }));
  expect(failedJobs[1]?.logTail?.trim().split("\n").at(-1)).toBe("line 249");
  expect(failedJobs[1]?.logTail?.split("\n").length).toBeLessThanOrEqual(200);
  expect(failedJobs[2]).toEqual(shownJob(6, {}));
  expect(asked(LOG(1))).toEqual([]);

  // It counts for a while, and older apps get the same.
  const { requestId: __, ...older } = await ctx.client.checkoutGithubGetCheckDetails({ cwd, ...FIELDS });
  expect(older).toEqual(answer);
  expect(asked(JOBS)).toHaveLength(1);
  // The log of a job that is done is not read again.
  await ctx.client.checkoutRefresh(cwd);
  expect(await details()).toEqual(answer);
  expect([JOBS, LOG(2), LOG(6)].map((words) => asked(words).length)).toEqual([2, 1, 2]);
}, 60_000);

test("a remark without a title hides all of them, as in Paseo", async () => {
  const remarks = [{ path: "a.ts", message: "Fine" }, { path: "b.ts", message: "No title", title: null }];
  const lone = { ...run, check_suite: null };
  ctx.daemon.gh.answer({ to: CHECK, json: lone }, { to: `${CHECK}/annotations?per_page=20`, json: remarks });
  const { details: found } = await details();
  expect(found).toEqual({ ...shown, workflowRunId: null });
  // Without a run of a workflow there are no jobs.
  expect(asked("api repos/team/app/actions")).toEqual([]);
}, 60_000);

test("details of a check that cannot be read say why", async () => {
  const refused = (message: string) => ({
    cwd,
    success: false,
    details: null,
    error: { code: "UNKNOWN", message },
  });
  const { checkRunId: _, ...unnamed } = FIELDS;
  expect(await details(unnamed)).toEqual(
    refused("Check details request must address a check by checkRunId or workflowRunId"),
  );
  expect(await details({ ...unnamed, workflowRunId: 5 })).toEqual(
    refused("GitHub getCheckDetails requires checkRunId"),
  );
  expect(await details({ checkRunId: 3 })).toEqual(
    refused("GitHub getCheckDetails requires repoOwner and repoName"),
  );
  ctx.daemon.gh.answer({ to: CHECK, fails: "HTTP 404: Not Found" });
  const failed = await details();
  expect(failed).toMatchObject({ success: false, details: null, error: { code: "UNKNOWN" } });
  expect(failed.error?.message).toContain("GitHub CLI command failed: gh api repos/team/app/check-runs/3");
  // A failure does not count for a while.
  ctx.daemon.gh.answer({ to: CHECK, json: { ...run, check_suite: null } }, { to: `${CHECK}/annotations`, json: [] });
  expect(await details()).toMatchObject({ success: true });

  cwd = root;
  expect(await details()).toEqual(refused(`No supported forge remote is configured for ${root}`));
}, 60_000);
