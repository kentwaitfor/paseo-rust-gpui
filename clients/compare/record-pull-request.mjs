// Asks the original app what its panel shows of random pull requests, and writes down what it says. The Rust client has
// to say the same: see paseo-pull-request/tests/shown.rs.
//
//   node record-pull-request.mjs <Paseo's source, at the version of the port> <file> [--stories 300] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;

const app = await buildApp(source, `
  export { mapPrPaneData, getActivityVerbKey, getStateLabelKey } from "@/git/pull-request-panel/data";
  export { buildPrTimeline } from "@/git/pull-request-panel/timeline";
  export { getActivityState, collapseActivity, expandActivity, getCollapsedEntryIds } from "@/git/pull-request-panel/activity-state";
  export { formatPullRequestThreadPath } from "@/git/pull-request-panel/activity-location";
  export { summarizeChecks } from "@/git/pull-request-panel/checks-summary";
  export * as chat from "@/git/pull-request-panel/context-attachment";
  export * as gitlab from "@/git/forges/gitlab";
  export { formatDuration } from "@/utils/time";
  export { getForgePresentation } from "@/git/forge";
  export { en } from "@/i18n/resources/en";
`, { "react-native": partly("Platform: { OS: 'web' }") });

const t = (key, all = {}) => {
  const text = key.split(".").reduce((found, part) => found[part], app.en);
  return text.replace(/{{(\w+)}}/g, (_, name) => all[name]);
};

const NOW = 1_800_000_000_000;
const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const given = (all) => Object.fromEntries(Object.entries(all).filter(([, value]) => value !== undefined));
  const upTo = (most) => Math.floor(random() * (most + 1));
  const some = (most, make) => Array.from({ length: upTo(most) }, (_, index) => make(index));
  const text = () => pick(["", " \n ", "Looks good", "  **Why** this?\n\n- one\n- two  ", "é 𝛑 — ok"]);

  const forge = pick(["github", "github", "gitlab", "gitea", "forgejo", "codeberg", "sourcehut"]);
  const check = (index) => given({
    name: pick(["build", "test", "lint"]) + index, status: pick(["success", "success", "failure", "pending", "skipped", "cancelled", "new"]),
    url: maybe(`https://example.com/check/${index}`, 0.8) ?? null, workflow: maybe(pick(["CI", ""])), duration: maybe(pick(["2m", "14s", ""])),
    checkRunId: maybe(100 + index), workflowRunId: maybe(200 + index), traits: maybe([pick(["manual", "action_required", "warning", "other"])], 0.2),
  });
  const gitlab = () => given({
    approvalsRequired: maybe(upTo(2)), approvalsGiven: maybe(upTo(2)), pipelineId: maybe(pick([null, 77]), 0.8),
    pipelineStatus: maybe(pick([null, "running", "success", "failed", "manual", "canceled"])), pipelineUrl: maybe(pick([null, "https://example.com/77"])),
  });
  const gitea = () => given({ mergeable: maybe(true), ciStatus: maybe(pick([null, "", "success", "WARNING", "warning", "error", "pending", "skipped"]), 0.8) });
  const facts = { gitlab: () => ({ forge: "gitlab", ...gitlab() }), github: () => ({ forge: "github" }), sourcehut: () => ({ forge: "sourcehut" }) }[forge]
    ?? (() => ({ forge: "gitea", ...gitea() }));
  const number = 1 + upTo(2000);
  const status = given({
    number, url: `https://example.com/pull/${number}`, title: pick(["Fix it", "", "Größer – «besser»"]),
    state: pick(["open", "open", "closed", "merged", "other"]), baseRefName: "main", headRefName: "feature", isMerged: random() < 0.1,
    isDraft: random() < 0.3, mergeable: "UNKNOWN", checks: random() < 0.25 ? [] : some(9, check), repoOwner: maybe("acme", 0.8), repoName: maybe("app", 0.8),
    projectPath: maybe("acme/group/app", 0.3), forgeSpecific: maybe(facts(), 0.7) ?? null,
  });

  const age = () => NOW - pick([-5, 0, upTo(59) * 1000, upTo(59) * MINUTE, upTo(24 * 60) * MINUTE, upTo(40) * DAY, upTo(900) * DAY]);
  const written = (index) => ({ id: `m${index}`, author: pick(["ann", "bob", "Zoë"]), authorUrl: null, avatarUrl: pick([null, "https://example.com/a.png"]),
    body: text(), createdAt: age(), url: `https://example.com/m${index}` });
  const thread = () => pick(["t1", "t1", "t2", "t3", "a-name-of-more-than-24-chars", ""]);
  const location = () => given({
    path: pick(["src/a.rs", "README.md"]), line: maybe(12), startLine: maybe(9, 0.3), threadId: maybe(thread(), 0.7),
    isResolved: maybe(random() < 0.4), isOutdated: maybe(random() < 0.4),
  });
  const item = (index) => (random() < 0.3
    ? { kind: "review", ...written(index), reviewState: pick(["approved", "changes_requested", "commented"]) }
    : given({ kind: "comment", ...written(index), reviewId: maybe(`m${upTo(index)}`), threadId: maybe(thread(), 0.3), threadIsResolved: maybe(random() < 0.4),
      location: maybe(location(), 0.6) }));
  const items = some(12, item);

  const data = app.mapPrPaneData(status, { prNumber: number, items }, NOW, forge);
  const { provider, activity, checks } = data;
  const about = { provider, forge, pullRequest: { number, title: data.title, url: data.url } };
  const entries = app.buildPrTimeline(activity);
  const ids = entries.flatMap((entry) => [entry.id, ...(entry.threads ?? []).map(({ id }) => id)]);
  const folds = some(3, () => [pick([number, number, number + 1]), pick(ids) ?? "m0", random() < 0.5]);
  let state = app.getActivityState();
  for (const [prNumber, activityId, isFolded] of folds) {
    state = (isFolded ? app.collapseActivity : app.expandActivity)(state, { prNumber, activityId });
  }
  const folded = app.getCollapsedEntryIds(state, { prNumber: number, entries });

  const part = (made) => made && [made.kind, made.id, made.title, made.subtitle, made.text, made.url];
  const ofMessage = (one) => part((one.kind === "comment" ? app.chat.buildPullRequestCommentContextAttachment : app.chat.buildPullRequestReviewContextAttachment)({ ...about, activity: one }));
  const ofThread = (one) => part(app.chat.buildPullRequestThreadContextAttachment({ ...about, thread: one }));
  const message = (one) => [one.id, one.author, one.avatarUrl, one.body, one.age, one.url, t(app.getActivityVerbKey(one)).toLowerCase(),
    app.chat.canAddPullRequestActivityToChat(one) ? ofMessage(one) : null];
  const threaded = (one) => ({ id: one.id, isFolded: folded.has(one.id), messages: one.comments.map(message), isResolved: one.isResolved ?? null,
    isOutdated: one.location?.isOutdated === true, place: one.location ? app.formatPullRequestThreadPath(one.location) : null, chat: ofThread(one) });
  const shownEntries = entries.map((entry) => {
    if (entry.kind === "thread") return threaded(entry);
    const root = entry.review ?? entry.activity;
    return { id: entry.id, isFolded: folded.has(entry.id), message: message(root), threads: (entry.threads ?? []).map(threaded) };
  });

  const words = () => maybe(pick([null, "", "some words"]), 0.6);
  const details = maybe(given({
    checkRunId: 1, name: "x", status: maybe(null), conclusion: maybe(pick([null, "failure"])), url: maybe(pick([null, "https://example.com/u"])),
    detailsUrl: maybe(pick([null, "", "https://example.com/d"])), truncated: random() < 0.3,
    output: maybe(pick([null, given({ title: words(), summary: words(), text: words() })])),
    annotations: some(3, () => given({ path: maybe("src/a.rs", 0.8), startLine: maybe(3), endLine: maybe(5), annotationLevel: maybe("failure"), message: maybe("no\nway") })),
    failedJobs: some(2, () => given({ jobId: 5, name: "job", status: maybe(pick([null, "completed"])), conclusion: maybe(pick([null, "failure"])),
      url: maybe(pick([null, "https://example.com/j"])), logTail: maybe(pick(["", "one\ntwo\n"])), logTruncated: maybe(random() < 0.5) })),
  }), 0.7) ?? null;
  const summary = app.summarizeChecks(checks, t);
  const checked = checks.map((one) => [one.name, one.workflow ?? null, one.timing ?? null, one.url,
    app.chat.canAddPullRequestCheckLogsToChat(one), part(app.chat.buildPullRequestCheckContextAttachment({ ...about, check: one, githubDetails: details }))]);

  const jobs = some(5, (index) => ({ id: index, name: `job ${index}`, stage: "s", status: pick(["success", "failed", "manual", "running", "canceled", "passed"]),
    allowFailure: random() < 0.4, durationSeconds: pick([null, 0, 0.4, 7, 60, 61.7, 3600, 3725, 90_000]) }));
  const pipeline = data.forgeSpecific?.forge === "gitlab" ? app.gitlab.deriveGitlabPipelineSummary(data.forgeSpecific) : null;
  const approvals = data.forgeSpecific?.forge === "gitlab" ? app.gitlab.deriveGitlabApprovals(data.forgeSpecific) : null;
  const counts = Object.entries(app.gitlab.countGitlabPipelineJobs(jobs)).filter(([, count]) => count > 0);
  const { numberPrefix, brandLabel } = app.getForgePresentation(forge);
  const shown = {
    request: [`${numberPrefix}${number}`, brandLabel, data.title, t(app.getStateLabelKey(data.state)), data.url,
      data.projectPath ?? (data.repoOwner && data.repoName ? `${data.repoOwner}/${data.repoName}` : null)],
    checks: checked,
    summary: [summary.headline, summary.detail, summary.groups.map(({ status, label, checks }) => [status, label, checks.map(({ name }) => name)])],
    entries: shownEntries,
    pipeline: pipeline && [pipeline.id, pipeline.rawStatus, pipeline.url, app.gitlab.isPipelineActiveStatus(pipeline.rawStatus)],
    approvals: approvals && [approvals.given, approvals.required],
    jobs: [counts, jobs.map((job) => [app.gitlab.classifyGitlabPipelineJob(job), job.durationSeconds > 0 ? app.formatDuration(job.durationSeconds * 1000) : null])],
  };
  return { seed, now: NOW, forge, status, items, folds, details, jobs, shown };
}

const lines = [];
const first = Number(values.seed);
for (let seed = first; seed < first + Number(values.stories); seed++) lines.push(JSON.stringify(story(seed)));
writeFileSync(file, `${lines.join("\n")}\n`);
