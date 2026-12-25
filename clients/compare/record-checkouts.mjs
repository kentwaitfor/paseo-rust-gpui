// Watches random folders in the original app, runs Git actions there, and lets the connection come and
// go. Writes down what the app asked for and what it then knew. The Rust client has to do the same: see
// paseo-client/tests/connection/checkouts.rs.
//
//   node record-checkouts.mjs <Paseo's source, at the version of the port> <file> --cache <folder>
//     [--stories 100] [--seed 1]
//
// `--cache` is the folder of the package @tanstack/query-core 5.90.20, which the app keeps its answers in.
// Its part for React is left out: here the story draws the screens.

import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { clock, playTheClock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" }, cache: { type: "string" } },
});
const [source, file] = positionals;
const cacheFolder = path.resolve(values.cache);
const { version } = JSON.parse(readFileSync(path.join(cacheFolder, "package.json"), "utf8"));
if (version !== "5.90.20") throw new Error(`Paseo 0.22.4 has query-core 5.90.20, and not ${version}`);
const core = path.join(cacheFolder, "build/modern/index.js");
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
playTheClock();
// Without this, the library takes itself for a part of a server, and then it neither asks again nor forgets.
globalThis.window = globalThis;

const played = (globalThis.played = {});
const app = await buildApp(source, `
  export { useCheckoutStatusQuery } from "@/git/use-status-query";
  export { useCheckoutPrStatusQuery } from "@/git/use-pr-status-query";
  export { useCheckoutCommitsQuery } from "@/git/use-commits-query";
  export { usePrPaneData } from "@/git/pull-request-panel/use-data";
  export { prPaneTimelineQueryKey } from "@/git/pull-request-panel/query-keys";
  export { applyCheckoutStatusUpdateFromEvent } from "@/git/checkout-status-cache";
  export { useCheckoutGitActionsStore, __resetCheckoutGitActionsStoreForTests as resetActions } from "@/git/actions-store";
  export * from "@/git/query-keys";
  export { queryClient } from "@/data/query-client";
  export { QueryObserver, onlineManager, focusManager, notifyManager } from "@tanstack/react-query";
`, {
  "@tanstack/react-query": `
    export * from ${JSON.stringify(core)};
    export const useQuery = (options) => played.useQuery(options);
    export const useQueries = undefined, useInfiniteQuery = undefined;`,
  react: `export const useMemo = (make) => make(), useCallback = (does) => does;`,
  "react-i18next": `export const useTranslation = () => ({ t: (key) => key });`,
  "tiny-invariant": `export default (fact, text) => { if (!fact) throw new Error(text); };`,
  "@/i18n/i18next": `export const i18n = { t: (key) => key };`,
  "@/runtime/host-runtime": `
    export const useHostRuntimeClient = () => played.client;
    export const useHostRuntimeIsConnected = () => played.isOnline;`,
  "@/git/pull-request-connection": `
    export const usePullRequestConnection = () => ({ client: played.client, isConnected: played.isOnline });`,
  "@/components/retained-panel": `export const useRetainedPanelActive = () => true;`,
  "@/stores/session-store": `
    const state = () => ({ sessions: { [played.host]: { client: played.client, serverInfo: played.serverInfo } } });
    export const useSessionStore = Object.assign((select) => select(state()), { getState: state });`,
});
const { DaemonClient } = await import(pathToFileURL(require.resolve("@getpaseo/client/internal/daemon-client")));
const { queryClient } = app;
app.onlineManager.setOnline(true);
app.focusManager.setFocused(true);
console.warn = () => {};

/** How the app names each folder. The daemon leaves out the slash at the end. */
const FOLDERS = ["/repo", "/repo/wt/"];
const named = (folder) => folder.replace(/\/$/, "");
const HOOKS = {
  status: app.useCheckoutStatusQuery, pull_request: app.useCheckoutPrStatusQuery, commits: app.useCheckoutCommitsQuery,
  activity: app.usePrPaneData,
};
const KEYS = {
  status: app.checkoutStatusQueryKey, pull_request: app.checkoutPrStatusQueryKey, commits: app.checkoutCommitsQueryKey,
};
const ACTIONS = {
  commit: ["commit", "commit"], pull: ["pull", "pull"], push: ["push", "push"], pull_and_push: ["pullAndPush", "pull-and-push"],
  refresh: ["refresh", "refresh"], create: ["createPr", "create-pr"], merge_squash: ["mergePr", "merge-pr-squash", { method: "squash" }],
  auto_rebase: ["enablePrAutoMerge", "enable-pr-auto-merge-rebase", { method: "rebase" }],
  auto_off: ["disablePrAutoMerge", "disable-pr-auto-merge"], merge_into: ["mergeBranch", "merge-branch", { baseRef: "main" }],
  merge_from: ["mergeFromBase", "merge-from-base", { baseRef: "main" }],
  discard: ["discardChanges", "discard-changes", { paths: ["a.txt", "b.txt"] }],
};
const session = (message) => JSON.stringify({ type: "session", message });

async function play(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  // The app remembers for good which host cannot tell of the activity.
  const HOST = (played.host = `host-${seed}`);
  Object.assign(clock, { steady: 0, slept: 0 });
  // What the last story left has to end before this one begins.
  queryClient.clear();
  clock.timers.clear();
  await settle();
  app.resetActions();
  clock.timers.clear();

  let asked = [];
  let settled = [];
  const sockets = [];
  const requests = [];
  const numbers = new Map();
  let news = null;
  let runs = 0;
  let renewals = 0;
  const features = {
    ownedSubscriptions: true, commitsList: random() < 0.85, commitBaseClassification: random() < 0.9,
    checkoutForgeSetAutoMerge: random() < 0.6, checkoutGithubSetAutoMerge: random() < 0.6,
  };

  /** What the daemon knows. */
  const world = new Map(FOLDERS.map((folder) => [named(folder), { kind: pick(["none", "git", "git", "worktree"]), count: 0, pull: null }]));
  const change = (own) => {
    own.count += 1;
    if (random() < 0.4) own.pull = random() < 0.8 ? { number: own.count, state: pick(["open", "merged"]) } : null;
  };
  const statusOf = (cwd) => {
    const { kind, count } = world.get(cwd);
    const more = count % 3 ? { baseRefExact: count % 2 ? "refs/heads/main" : null } : {};
    if (kind === "none") {
      return {
        cwd, isGit: false, isPaseoOwnedWorktree: false, repoRoot: null, currentBranch: null, isDirty: null, baseRef: null,
        aheadBehind: null, aheadOfOrigin: null, behindOfOrigin: null, hasRemote: false, remoteUrl: null, error: null,
      };
    }
    const isPaseoOwnedWorktree = kind === "worktree";
    return {
      cwd, isGit: true, isPaseoOwnedWorktree, repoRoot: cwd, ...(isPaseoOwnedWorktree ? { mainRepoRoot: "/repo" } : {}),
      currentBranch: `b${count}`, isDirty: count % 2 === 0, baseRef: "main", ...more, aheadBehind: { ahead: count, behind: 0 },
      aheadOfOrigin: count, behindOfOrigin: null, hasRemote: true, remoteUrl: "https://example.com/a.git", error: null,
    };
  };
  const pullOf = (cwd) => {
    const { pull, count } = world.get(cwd);
    const repository = pull && pull.number % 6 !== 0 ? { repoOwner: "somebody", repoName: "something" } : {};
    const status = pull && {
      ...repository,
      number: pull.number, url: "https://example.com/1", title: "x", state: pull.state, baseRefName: "main", headRefName: "b",
      isMerged: pull.state === "merged",
    };
    const auth = count % 4 === 0 ? {} : { authState: ["authenticated", "cli_missing", "something new"][count % 3] };
    return { cwd, status, githubFeaturesEnabled: count % 5 !== 0, ...auth, error: null };
  };
  const commitsOf = (cwd) => ({
    cwd, baseRef: "main", error: null,
    commits: Array.from({ length: world.get(cwd).count % 4 }, (_, index) => ({
      sha: `${index}`.repeat(40), shortSha: `${index}`.repeat(7), subject: "s", authorName: "a", authorDate: "2026-01-01T00:00:00Z",
      isOnRemote: true, isOnBase: index > 0, files: [],
    })),
  });

  const openSocket = () => {
    const number = sockets.length;
    const heard = { open: new Set(), close: new Set(), error: new Set(), message: new Set() };
    const socket = {
      readyState: 0,
      emit: (event, value) => [...heard[event]].forEach((listener) => listener(value)),
      addEventListener: (event, listener) => heard[event].add(listener),
      removeEventListener: (event, listener) => heard[event].delete(listener),
      close() {},
      send(json) {
        const { type, message } = JSON.parse(json);
        if (type !== "session") return;
        const { requestId, ...request } = message;
        requests.push({ ...request, id: requestId, socket: number });
        asked.push({ requestId, request });
      },
    };
    sockets.push(socket);
    return socket;
  };

  // Screens. Each draws one part of one folder.
  const views = [];
  const render = (view) => {
    // The panel of a pull request asks for two things.
    let number = 0;
    played.useQuery = (options) => {
      const own = queryClient.defaultQueryOptions(options);
      const known = view.observers[number];
      number += 1;
      if (known) {
        known.setOptions(own);
        return known.getCurrentResult();
      }
      const observer = new app.QueryObserver(queryClient, own);
      view.observers.push(observer);
      // As the library's part for React does.
      const redraw = app.notifyManager.batchCalls(() => view.part === "activity" && view.isOpen && render(view));
      view.stops.push(observer.subscribe(redraw));
      return observer.getCurrentResult();
    };
    HOOKS[view.part]({ serverId: HOST, cwd: view.folder, enabled: true });
  };

  const close = (view) => {
    view.isOpen = false;
    for (const stop of view.stops) stop();
  };

  const client = new DaemonClient({
    url: "ws://daemon.example/ws", clientId: "test", clientType: "cli", webSocketFactory: openSocket,
    livenessHeartbeat: false, logger: { debug() {}, info() {}, warn() {}, error() {} },
  });
  Object.assign(played, { client, isOnline: false, serverInfo: null });
  client.observeEvents(["checkout_status_update"]).subscribe({
    snapshot() {},
    update: (message) => app.applyCheckoutStatusUpdateFromEvent({ queryClient, serverId: HOST, message }),
  });
  client.subscribeConnectionStatus(({ status }) => {
    const isOnline = status === "connected";
    if (isOnline === played.isOnline) return;
    played.isOnline = isOnline;
    if (isOnline) {
      played.serverInfo = { features };
      void app.invalidateCheckoutGitQueriesForServer(queryClient, HOST);
    }
    for (const view of views) render(view);
  });

  const last = () => sockets.length - 1;
  const isOpen = () => sockets.length > 0 && sockets[last()].readyState < 2;
  const greeted = () => isOpen() && sockets[last()].readyState === 1;
  const waiting = () => requests.filter((one) => !one.answered && one.socket === last());
  const say = (type, payload) => ({ act: "say", socket: last(), text: session({ type, payload }) });
  const nothing = { act: "wait", time: 0 };

  const answer = (request) => {
    request.answered = true;
    const payload = { requestId: request.id };
    if (request.type === "session.events.set_subscription.request") {
      news = payload.subscriptionId = `events-${numbers.get(request.id)}`;
      return say("session.events.set_subscription.response", payload);
    }
    const type = request.type.endsWith(".request") ? request.type.replace(/request$/, "response") : request.type.replace(/_request$/, "_response");
    if (request.type === "pull_request_timeline_request" && random() < 0.1) {
      return say("rpc_error", { ...payload, requestType: request.type, error: "unknown", code: "unknown_schema" });
    }
    if (random() < 0.2) return say("rpc_error", { ...payload, error: "not now", code: "busy" });
    const cwd = named(request.cwd);
    if (request.type === "checkout_status_request") return say(type, { ...payload, ...statusOf(cwd) });
    if (request.type === "checkout_pr_status_request") return say(type, { ...payload, ...pullOf(cwd) });
    if (request.type === "pull_request_timeline_request") {
      const items = Array.from({ length: world.get(cwd).count % 3 }, (_, index) => ({ kind: "comment", id: `${index}` }));
      return say(type, { ...payload, cwd, prNumber: request.prNumber, items });
    }
    if (request.type === "checkout.commits.list.request") {
      const failed = random() < 0.15 ? { commits: [], error: { code: "UNKNOWN", message: "no commits" } } : {};
      return say(type, { ...payload, ...commitsOf(cwd), ...failed });
    }
    const isBad = random() < 0.2;
    if (!isBad) change(world.get(cwd));
    const error = isBad && random() < 0.8 ? { code: "MERGE_CONFLICT", message: "it did not work" } : null;
    const more = {
      checkout_commit_request: {}, checkout_pr_create_request: { url: isBad ? null : "https://example.com/1", number: isBad ? null : 1 },
      "checkout.forge.set_auto_merge.request": { enabled: request.enabled }, "checkout.github.set_auto_merge.request": { enabled: request.enabled },
    };
    return say(type, { ...payload, cwd, success: !isBad, error, ...more[request.type] });
  };
  const tell = () => {
    const cwd = named(pick(FOLDERS));
    if (random() < 0.7) change(world.get(cwd));
    if (!news) return nothing;
    const prStatus = random() < 0.5 ? { prStatus: { ...pullOf(cwd), requestId: "x" } } : {};
    return say("checkout_status_update", { subscriptionId: news, requestId: "x", ...statusOf(cwd), ...prStatus });
  };

  const ACTS = [
    [1.5, () => true, () => ({ act: "wait", time: pick([200, 700, 1000, 2000, 4000, 9000]) })],
    // If the news and a question time out at once, the two clients give up in another order. So the news never do.
    [0.4, () => !waiting().some(({ type }) => type.startsWith("session.events")), () => ({
      act: "wait", time: pick([31_000, 61_000, 301_000]),
    })],
    [20, () => !client.isConnected, () => ({ act: "connect" })],
    [40, () => isOpen() && sockets[last()].readyState === 0, () => ({ act: "opened", socket: last() })],
    [60, () => greeted() && !client.isConnected, () => ({
      act: "say", socket: last(),
      text: session({ type: "status", payload: { status: "server_info", serverId: HOST, hostname: null, version: null, features } }),
    })],
    [4, () => views.length < 6, () => ({ act: "watch", folder: pick(FOLDERS), part: pick(Object.keys(HOOKS)) })],
    [3, () => views.length > 0, () => ({ act: "unwatch", view: Math.floor(random() * views.length) })],
    [1, () => true, () => ({ act: "renew", folder: pick(FOLDERS) })],
    [5, () => true, () => ({ act: "run", folder: pick(FOLDERS), action: pick(Object.keys(ACTIONS)) })],
    [18, () => client.isConnected && waiting().length > 0, () => answer(pick(waiting()))],
    [5, () => client.isConnected, tell],
    [0.7, isOpen, () => ({ act: "closed", socket: last(), code: 1006, reason: "" })],
  ];
  const perform = async (step) => {
    const socket = sockets[step.socket];
    switch (step.act) {
      case "wait": return clock.advance(step.time);
      case "connect": return void client.connect().catch(() => {});
      case "watch": {
        const view = { folder: step.folder, part: step.part, observers: [], stops: [], isOpen: true };
        views.push(view);
        return render(view);
      }
      case "unwatch": return close(views.splice(step.view, 1)[0]);
      case "renew": {
        const number = renewals++;
        return void app.invalidateCheckoutGitQueriesForClient(queryClient, { serverId: HOST, cwd: step.folder })
          .then(() => settled.push(`renewal ${number}`));
      }
      case "run": {
        const number = runs++;
        const [name, , more] = ACTIONS[step.action];
        const done = (outcome) => settled.push(`${number} ${outcome}`);
        return void app.useCheckoutGitActionsStore.getState()[name]({ serverId: HOST, cwd: step.folder, ...more })
          .then(() => done("ok"), (error) => done(error.message));
      }
      case "opened":
        socket.readyState = 1;
        return socket.emit("open");
      case "closed":
        socket.readyState = 3;
        news = null;
        return socket.emit("close", { code: step.code, reason: step.reason });
      case "say": return socket.emit("message", { data: step.text });
    }
  };

  /** What the app knows of a folder, in words that both clients have. */
  const describe = (folder) => {
    const known = (part, write) => {
      const state = queryClient.getQueryState(KEYS[part](HOST, folder));
      return told(state, write);
    };
    const told = (state, write) => {
      if (!state) return "";
      const { data, fetchStatus, error } = state;
      return [data ? write(data) : "", fetchStatus === "idle" ? "" : "loading", error?.message ?? ""].join("/");
    };
    const pull = queryClient.getQueryData(KEYS.pull_request(HOST, folder))?.status;
    const isWatched = views.some((view) => view.part === "activity" && view.folder === folder);
    const prNumber = pull?.number ?? null;
    const activity = isWatched && prNumber !== null
      ? told(queryClient.getQueryState(app.prPaneTimelineQueryKey({ serverId: HOST, cwd: folder, prNumber })), (own) => `${own.prNumber}: ${own.items.length}`)
      : "";
    const progress = Object.entries(ACTIONS).flatMap(([name, [, actionId]]) => {
      const now = app.useCheckoutGitActionsStore.getState().getStatus({ serverId: HOST, cwd: folder, actionId });
      return now === "idle" ? [] : [`${name} ${now}`];
    });
    return [
      known("status", (own) => [own.isGit ? own.currentBranch : "no git", own.baseRef, own.isDirty, own.mainRepoRoot, own.aheadOfOrigin].join(" ")),
      known("pull_request", (own) => [own.status?.number, own.status?.state, own.authState, own.githubFeaturesEnabled].join(" ")),
      known("commits", (own) => [own.baseRef, ...own.commits.map(({ shortSha, isOnBase }) => `${shortSha}${isOnBase ? "+" : ""}`)].join(" ")),
      activity,
      progress.join(" "),
    ].map((part) => part.replace(/^\/+$/, "")).join(" | ");
  };

  const steps = [];
  const shown = {};
  for (let count = 0; count < 120; count += 1) {
    const able = ACTS.filter(([, makesSense]) => makesSense());
    let place = random() * able.reduce((sum, [weight]) => sum + weight, 0);
    const [, , make] = able.find(([weight]) => (place -= weight) < 0) ?? able.at(-1);
    const step = make();
    const kept = { ...step };
    if (step.text) for (const [id, number] of numbers) kept.text = kept.text.replaceAll(id, `request-${number}`);
    asked = [];
    settled = [];
    await perform(step);
    await settle();
    // The library tells its news a little later.
    await clock.advance(1);
    const folders = {};
    for (const folder of FOLDERS) {
      const now = describe(folder);
      if (now !== shown[folder]) folders[folder] = shown[folder] = now;
    }
    // Nobody waits for the order between what is asked at once.
    const placeOf = ({ request: { type, cwd } }) => `${type} ${cwd ?? ""}`;
    const inOrder = asked.toSorted((one, other) => (placeOf(one) < placeOf(other) ? -1 : +(placeOf(one) > placeOf(other))));
    for (const { requestId } of inOrder) numbers.set(requestId, numbers.size);
    steps.push({ ...kept, sent: inOrder.map(({ request }) => request), folders, settled: settled.toSorted() });
  }
  views.forEach(close);
  return { seed, steps };
}

const first = Number(values.seed);
const stories = [];
for (let count = 0; count < Number(values.stories); count += 1) stories.push(await play(first * 100_000 + count));
writeFileSync(file, `${stories.map((story) => JSON.stringify(story)).join("\n")}\n`);
const steps = stories.flatMap((story) => story.steps);
console.log(`${stories.length} stories, ${steps.length} steps, ${steps.flatMap(({ sent }) => sent).length} requests`);
process.exit(0);
