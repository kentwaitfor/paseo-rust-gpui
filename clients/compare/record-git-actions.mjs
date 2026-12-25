// Asks the original app which Git actions it offers in random repositories, and writes down what it says. The Rust
// client has to say the same: see paseo-git-actions/tests/offered.rs.
//
//   node record-git-actions.mjs <Paseo's source, at the version of the port> <file> [--stories 400] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "400" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;

/** What the hooks of the app get. They are called once for each story, and only these two states matter. */
const now = (globalThis.now = { states: [], status: null, request: null, texts: {} });
const translate = `
  const t = (key, all = {}) => {
    const find = (key) => key.split(".").reduce((found, part) => found?.[part], globalThis.now.texts);
    const text = (all.context && find(key + "_" + all.context)) ?? find(key) ?? key;
    return text.replace(/{{(\\w+)}}/g, (_, name) => all[name]);
  };`;
const app = await buildApp(source, `
  export { useGitActions } from "@/git/use-actions";
  export { useCheckoutGitActionsStore } from "@/git/actions-store";
  export { fetchCheckoutStatus } from "@/git/checkout-status-cache";
  export { normalizeCheckoutPrStatusPayload } from "@/git/pr-status";
  export { useSessionStore } from "@/stores/session-store";
  export { en } from "@/i18n/resources/en";
`, {
  react: partly(`
    useState: (first) => [globalThis.now.states.length ? globalThis.now.states.shift() : first, () => {}],
    useMemo: (make) => make(), useCallback: (act) => act, useRef: (current) => ({ current }), useEffect() {},
    useSyncExternalStore: () => false, createContext: () => ({}), useContext: () => ({}),
    memo: (part) => part, forwardRef: (part) => part, lazy: (part) => part, createElement: () => ({}),`),
  "react-i18next": partly("useTranslation: () => ({ t })", translate),
  i18next: partly("createInstance: () => i18n", `${translate} const i18n = { t, use: () => i18n, init: async () => {}, on() {}, language: "en" };`),
  "@tanstack/react-query": partly(`
    queryOptions: (all) => all,
    useQuery({ queryKey: [kind] }) {
      const data = kind === "checkoutStatus" ? globalThis.now.status : globalThis.now.request;
      return { data: data ?? undefined, isLoading: false };
    },`),
}, ["use-actions.tsx"]);
now.texts = app.en;

const ACTIONS = [
  "commit", "pull", "push", "pull-and-push", "create-pr", "merge-pr-squash", "merge-pr-merge", "merge-pr-rebase",
  "enable-pr-auto-merge-squash", "enable-pr-auto-merge-merge", "enable-pr-auto-merge-rebase", "disable-pr-auto-merge",
  "merge-branch", "merge-from-base",
];
const BASES = ["main", "origin/main", "refs/heads/main", "refs/remotes/origin/main", "refs/remotes/fork/main", "refs/tags/v1", "", "feature"];

async function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const given = (all) => Object.fromEntries(Object.entries(all).filter(([, value]) => value !== undefined));
  const count = () => pick([0, 0, 1, 3]);
  const isOwned = random() < 0.4;
  const isGit = random() < 0.97;
  const base = pick(BASES);
  const status = given({
    cwd: "/work", requestId: "r", error: random() < 0.04 ? { code: "UNKNOWN", message: "no" } : null, isGit, hasRemote: random() < 0.8,
    isPaseoOwnedWorktree: isGit && isOwned, repoRoot: isGit ? "/work" : null, ...(isGit && isOwned && { mainRepoRoot: "/main" }),
    currentBranch: isGit ? pick(["feature", "feature", "main", null]) : null, isDirty: isGit ? random() < 0.25 : null,
    baseRef: isGit ? (isOwned ? base : pick([base, null])) : null, baseRefExact: maybe(pick([...BASES, null])),
    aheadBehind: isGit ? pick([null, { ahead: count(), behind: count() }, { ahead: count(), behind: count() }]) : null,
    aheadOfOrigin: isGit ? pick([null, 0, 0, 2]) : null, behindOfOrigin: isGit ? pick([null, 0, 0, 2]) : null, remoteUrl: null,
    baseRefBranch: maybe(pick([null, { branch: pick(["main", "feature"]), remote: pick([null, "origin", "fork"]), isCurrent: random() < 0.3 }])),
    upstreamState: maybe(pick(["tracked", "none", "gone", "unknown"])), pullRemote: maybe(pick([null, "origin"]), 0.7),
    pushRemote: maybe(pick([null, "origin"]), 0.7), firstPushRemote: maybe(pick([null, "origin"])),
  });
  // By chance alone a branch is hardly ever ready to be merged.
  const isReady = random() < 0.5;
  if (isReady && isGit) {
    Object.assign(status, { error: null, isDirty: false, currentBranch: "feature", hasRemote: true, aheadBehind: { ahead: 2, behind: 0 } });
    Object.assign(status, { aheadOfOrigin: 0, behindOfOrigin: 0, upstreamState: "tracked" });
    Object.assign(status, { baseRef: "main", baseRefExact: "refs/heads/main", baseRefBranch: { branch: "main", remote: null, isCurrent: false } });
  }
  const github = () => given({
    mergeStateStatus: maybe(pick(["CLEAN", "HAS_HOOKS", "BLOCKED", "BLOCKED", null]), 0.9),
    autoMergeRequest: maybe(pick([null, null, { mergeMethod: "SQUASH" }])),
    viewerCanEnableAutoMerge: maybe(random() < 0.8), viewerCanDisableAutoMerge: maybe(random() < 0.6),
    repository: maybe(given({
      autoMergeAllowed: maybe(true, 0.9), mergeCommitAllowed: maybe(random() < 0.7), squashMergeAllowed: maybe(random() < 0.7),
      rebaseMergeAllowed: maybe(random() < 0.7), viewerDefaultMergeMethod: maybe(pick(["SQUASH", "MERGE", "REBASE", "OTHER", null])),
    }), 0.9),
    isMergeQueueEnabled: maybe(random() < 0.2), isInMergeQueue: maybe(random() < 0.2),
  });
  const gitlab = () => given({
    detailedMergeStatus: maybe(pick(["mergeable", "ci_still_running", null])), mergeStatus: maybe(pick(["can_be_merged", "cannot_be_merged", null])),
    hasConflicts: maybe(random() < 0.3), pipelineStatus: maybe(pick(["running", "scheduled", "success", "manual", null])),
    mergeWhenPipelineSucceeds: maybe(random() < 0.4),
  });
  const gitea = () => given({ mergeable: maybe(random() < 0.8), hasMerged: maybe(random() < 0.2) });
  const forge = pick([undefined, "github", "github", "gitlab", "gitea", "forgejo", "codeberg", "sourcehut"]);
  const facts = { github, gitlab, gitea, forgejo: gitea, codeberg: gitea }[forge ?? "github"] ?? (() => ({}));
  const broken = () => ({ forge: "github", isInMergeQueue: "yes" });
  const request = maybe(given({
    cwd: "/work", requestId: "r", githubFeaturesEnabled: random() < 0.85, error: null, forge,
    status: maybe(given({
      url: "https://example.com/1", title: "", state: pick(["open", "open", "open", "closed", "merged"]), baseRefName: "main", headRefName: "feature",
      isMerged: random() < 0.1, isDraft: maybe(random() < 0.3), mergeable: maybe(pick(["MERGEABLE", "MERGEABLE", "CONFLICTING", "UNKNOWN"]), 0.9),
      github: maybe(github(), 0.3), forgeSpecific: maybe(random() < 0.1 ? broken() : { forge: forge ?? "github", ...facts() }, 0.7),
    }), 0.75) ?? null,
  }), 0.9) ?? null;
  if (isReady && request?.status) Object.assign(request.status, { state: "open", isMerged: false, isDraft: false, mergeable: "MERGEABLE" });
  const does = Object.fromEntries(ACTIONS.filter(() => random() < 0.08).map((action) => [action, pick(["pending", "success"])]));
  const archive = pick(["ready", "ready", "running", "unknown"]);
  const shipped = random() < 0.1;
  const ships = pick(["pr", "pr", "merge"]);
  const setsAutoMerge = random() < 0.85;

  const workspace = {
    id: "w", workspaceKind: "worktree", workspaceDirectory: "/work", name: "w", diffStat: null, gitRuntime: { isDirty: null, aheadOfOrigin: null },
    archivingAt: archive === "running" ? "2026-01-01T00:00:00.000Z" : null,
  };
  app.useSessionStore.setState({ sessions: { h: {
    serverInfo: { features: { checkoutForgeSetAutoMerge: setsAutoMerge } },
    workspaces: new Map(archive === "unknown" ? [] : [["w", workspace]]),
  } } });
  app.useCheckoutGitActionsStore.setState({ statusByCheckout: { "h::/work": does } });
  const client = { getCheckoutStatus: async () => status };
  now.status = await app.fetchCheckoutStatus({ client, serverId: "h", cwd: "/work" });
  now.request = request && app.normalizeCheckoutPrStatusPayload(request);
  now.states = [shipped, ships];
  const { gitActions } = app.useGitActions({ serverId: "h", workspaceId: "w", cwd: "/work", icons: {} });
  const plain = (action) => action && [
    action.id, action.label, action.pendingLabel, action.successLabel, action.disabled, action.status, action.unavailableMessage ?? null, action.startsGroup,
  ];
  if (gitActions.menu.length > 0) throw new Error("there are more actions in a menu of their own");
  const offered = { first: plain(gitActions.primary), others: gitActions.secondary.map(plain) };
  return { seed, status, request, does, archive, shipped, ships, setsAutoMerge, offered };
}

const lines = [];
const first = Number(values.seed);
for (let seed = first; seed < first + Number(values.stories); seed++) lines.push(JSON.stringify(await story(seed)));
writeFileSync(file, `${lines.join("\n")}\n`);
