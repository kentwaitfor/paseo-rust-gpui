// Pull requests that nobody opened, as a daemon would tell of them.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const web = (path: string) => `https://example.com/acme/app/${path}`;
const check = (name: string, status: string, more = {}) => ({ name, status, url: web(name), ...more });

const base = {
  number: 128, url: web("pull/128"), title: "Keep the place in a long list when new messages come in", state: "open",
  baseRefName: "main", headRefName: "feature", isMerged: false, isDraft: false, mergeable: "MERGEABLE",
  checks: [
    check("build", "success", { workflow: "CI", duration: "2m 14s", checkRunId: 1 }),
    check("lint", "success", { duration: "31s", checkRunId: 2 }),
    check("test on a computer with a long name that has no room", "failure", { workflow: "A workflow with a long name", duration: "4m 2s", checkRunId: 3 }),
    check("deploy", "pending", { duration: "1m", checkRunId: 4 }),
    check("docs", "skipped", { checkRunId: 5 }),
  ],
  checksStatus: "failure", reviewDecision: null, repoOwner: "acme", repoName: "app", forgeSpecific: null,
};

export function pullRequests(now: number) {
  const written = (id: string, author: string, ago: number, body: string) =>
    ({ id, author, authorUrl: null, avatarUrl: null, body, createdAt: now - ago, url: web(`c/${id}`) });
  const thread = (id: string, more = {}) => ({ threadId: id, path: "src/list/place.rs", line: 48, startLine: 41, isResolved: false, isOutdated: false, ...more });
  const items = [
    { kind: "comment", ...written("c1", "ann", 2 * DAY + HOUR, "Can this go in **today**?\n\n- the list jumps\n- see `place.rs`") },
    { kind: "review", ...written("r1", "bob", DAY, "Two things before this goes in."), reviewState: "changes_requested" },
    { kind: "comment", ...written("c2", "bob", DAY, "What if there are *no* rows?"), reviewId: "r1", location: thread("t1") },
    { kind: "comment", ...written("c3", "ann", 5 * HOUR, "Then it stays at the start."), location: thread("t1") },
    { kind: "comment", ...written("c4", "bob", DAY, "Name this."), reviewId: "r1", location: thread("t2", { path: "src/main.rs", line: 7, startLine: undefined, isResolved: true }) },
    { kind: "comment", ...written("c5", "carla-with-a-long-name", 3 * HOUR, "Does the phone need this too?"), threadId: "d1" },
    { kind: "comment", ...written("c6", "dan", 2 * HOUR, "This was about older lines."), location: thread("t3", { path: "README.md", line: undefined, startLine: undefined, isOutdated: true }) },
    { kind: "review", ...written("r2", "carla-with-a-long-name", 12 * MINUTE, ""), reviewState: "approved" },
  ];
  const job = (name: string, status: string, more = {}) => ({ id: name.length, name, stage: "test", status, url: web(name), allowFailure: false, durationSeconds: 75, ...more });
  return {
    open: { forge: "github", status: base, items },
    draft: { forge: "github", status: { ...base, isDraft: true, title: "Try it", checks: [], repoOwner: undefined }, items: [] },
    merged: { forge: "gitea", status: { ...base, isMerged: true, state: "merged", checks: base.checks.slice(0, 1) }, items: items.slice(0, 1) },
    closed: { forge: "github", status: { ...base, state: "closed", checks: [
      check("ask", "pending", { traits: ["action_required"] }), check("old", "failure", { traits: ["warning"] }), check("later", "pending", { traits: ["manual"] }),
    ] }, items: items.slice(7) },
    gitlab: {
      forge: "gitlab",
      status: { ...base, projectPath: "acme/group/app", forgeSpecific: {
        forge: "gitlab", approvalsRequired: 2, approvalsGiven: 1, pipelineId: 77, pipelineStatus: "running", pipelineUrl: web("pipelines/77"),
      } },
      items: items.slice(5, 6),
      pipeline: { id: 77, status: "running", url: web("pipelines/77"), stages: [
        { name: "build", status: "success", jobs: [job("compile", "success")] },
        { name: "test", status: "running", jobs: [
          job("units", "running", { durationSeconds: null }), job("flaky", "failed", { allowFailure: true, durationSeconds: 3725 }), job("ship", "manual", { durationSeconds: null }),
        ] },
      ] },
    },
  };
}
