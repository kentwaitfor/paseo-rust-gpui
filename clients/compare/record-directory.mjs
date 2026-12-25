// Plays random stories to the part of the original app that keeps projects, workspaces and agents,
// and writes down what it asked for and what it then knew. The Rust client has to do the same: see
// paseo-client/tests/connection/directory.rs.
//
//   node record-directory.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1]
//
// Nobody publishes the app as a package, so this needs its source. It builds what it needs from
// there, on top of the published client.

import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { clock, playTheClock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const require = createRequire(new URL("../../parity/package.json", import.meta.url));

/** As much of zustand, which holds the state of the app, as the original uses here. */
const STORE = `
  const make = (init) => {
    let state;
    const listeners = new Set();
    const api = {
      getState: () => state,
      setState(change, replaces) {
        const next = typeof change === "function" ? change(state) : change;
        if (Object.is(next, state)) return;
        const before = state;
        state = replaces || typeof next !== "object" ? next : { ...state, ...next };
        for (const listener of [...listeners]) listener(state, before);
      },
      subscribe(listener) {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
    };
    state = init(api.setState, api.getState, api);
    return Object.assign(() => state, api);
  };
  export const create = (init) => (init ? make(init) : make);
  export const persist = (init) => init;
  export const subscribeWithSelector = persist;
  export const createJSONStorage = () => undefined;
  export const useShallow = (select) => select;
  export const shallow = Object.is;
`;

/** Builds the parts of the app. What has to do with a screen or a disk is left out. */
async function build() {
  const app = path.resolve(source, "packages/app/src");
  const plugin = {
    name: "paseo",
    setup(build) {
      build.onResolve({ filter: /^[^./]/ }, ({ path: name, kind }) => {
        if (kind === "entry-point") return;
        if (name.startsWith("@/")) return build.resolve(`./${name.slice(2)}`, { resolveDir: app, kind });
        if (name.startsWith("zustand")) return { path: name, namespace: "store" };
        if (!/^(@getpaseo\/|fast-deep-equal$|zod$)/.test(name)) return { path: name, namespace: "nothing" };
        return { path: pathToFileURL(require.resolve(name)).href, external: true };
      });
      build.onLoad({ filter: /.*/, namespace: "store" }, () => ({ contents: STORE }));
      build.onLoad({ filter: /.*/, namespace: "nothing" }, () => ({
        contents: `const nothing = new Proxy(function () {}, {
          get: (_, name) => (name === "__esModule" ? false : name === Symbol.toPrimitive ? () => "" : nothing),
          apply: () => nothing, construct: () => nothing, getPrototypeOf: () => nothing,
        }); module.exports = nothing;`,
        loader: "js",
      }));
    },
  };
  const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-app-"));
  const outfile = path.join(folder, "app.mjs");
  await require("esbuild").build({
    stdin: {
      contents: `
        export { DirectorySync } from "@/runtime/directory-sync";
        export { useSessionStore } from "@/stores/session-store";
        export * from "@/contexts/session-workspace-upserts";
      `,
      resolveDir: app,
    },
    bundle: true, format: "esm", platform: "node", outfile, plugins: [plugin], logLevel: "error",
    define: { __DEV__: "false" },
  });
  try {
    return await import(pathToFileURL(outfile));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

const { DirectorySync, useSessionStore, ...intents } = await build();
const { DaemonClient } = await import(pathToFileURL(require.resolve("@getpaseo/client/internal/daemon-client")));
playTheClock();

const session = (message) => JSON.stringify({ type: "session", message });
const time = (minute) => new Date(Date.UTC(2026, 0, 1, 0, minute)).toISOString();

const agentOf = (id, minute, more) => ({
  id, provider: "codex", cwd: `/repo/${id}`, model: null, createdAt: time(0), updatedAt: time(minute),
  lastUserMessageAt: null, status: "idle",
  capabilities: {
    supportsStreaming: true, supportsSessionPersistence: true, supportsDynamicModes: true,
    supportsMcpServers: true, supportsReasoningStream: true, supportsToolInvocations: true,
  },
  currentModeId: null, availableModes: [], pendingPermissions: [], persistence: null, labels: {}, ...more,
});
const placementOf = (name) => name && {
  projectKey: name, projectName: name, workspaceName: null,
  checkout: {
    cwd: "/repo", isGit: false, currentBranch: null, remoteUrl: null, worktreeRoot: null,
    isPaseoOwnedWorktree: false, mainRepoRoot: null,
  },
};
const projectOf = (projectId, name) => ({
  projectId, projectKey: projectId, projectDisplayName: name, projectCustomName: null, projectRootPath: "/repo",
  projectKind: "git",
});
const workspaceOf = (id, projectId, name) => ({
  id, projectId, projectDisplayName: projectId ?? "", projectRootPath: "/repo", workspaceDirectory: `/repo/${id}`,
  projectKind: "git", workspaceKind: "local_checkout", name, status: "done", statusEnteredAt: null,
  activityAt: null, archivingAt: null, diffStat: null, scripts: [],
});
const scriptOf = (scriptName) => ({
  scriptName, type: "script", hostname: "h", port: null, lifecycle: "running", health: null,
});

/** What a daemon knows, and how it tells what changed. */
class World {
  generation = 1;
  seq = 0;
  minute = 1;
  kinds = { agents: new Map(), projects: new Map(), workspaces: new Map() };
  gone = { agents: new Map(), projects: new Map(), workspaces: new Map() };

  constructor(random) {
    this.random = random;
    this.pick = (list) => list[Math.floor(random() * list.length)];
  }

  put(kind, id, value) {
    this.seq += 1;
    this.kinds[kind].set(id, { seq: this.seq, value });
    this.gone[kind].delete(id);
    return value;
  }

  drop(kind, id) {
    this.seq += 1;
    this.kinds[kind].delete(id);
    this.gone[kind].set(id, this.seq);
  }

  /** Changes something, and gives the news of it: whom it is for, and what it says. */
  change() {
    const { random, pick } = this;
    if (random() < 0.03) {
      this.generation += 1;
      this.seq = 1;
      for (const kind of Object.values(this.kinds)) for (const one of kind.values()) one.seq = 1;
      for (const kind of Object.values(this.gone)) kind.clear();
    }
    const place = () => (random() < 0.1 ? {} : { generation: `g${this.generation}`, seq: this.seq });
    const kind = pick(["agents", "agents", "agents", "projects", "workspaces", "workspaces", "scripts"]);
    const project = pick(["p0", "p1", "p2"]);
    const workspace = pick(["w0", "w1", "w2", "w3", "w4"]);
    this.minute += 1;
    if (kind === "agents") {
      const id = pick(["a0", "a1", "a2", "a3", "a4"]);
      if (random() < 0.25) {
        this.drop(kind, id);
        return ["agents", "agent_update", { kind: "remove", agentId: id, ...place() }];
      }
      const usage = random() < 0.5 ? { lastUsage: { inputTokens: this.minute } } : {};
      const metrics = random() < 0.2 ? { sessionMetrics: [{ label: "m", value: `${this.minute}` }] } : {};
      const owner = random() < 0.8 ? { workspaceId: workspace } : {};
      const old = random() < 0.25 ? 3 : 0;
      const agent = agentOf(id, this.minute - old, { title: `t${this.minute}`, ...usage, ...metrics, ...owner });
      const where = pick([undefined, null, project, project]);
      this.put(kind, id, { agent, project: placementOf(where ?? null) });
      return ["agents", "agent_update", {
        kind: "upsert", agent, ...(where === undefined ? {} : { project: placementOf(where) }), ...place(),
      }];
    }
    if (kind === "projects") {
      if (random() < 0.2) {
        this.drop(kind, project);
        return ["projects", "project.update", { kind: "remove", projectId: project, ...place() }];
      }
      const value = this.put(kind, project, projectOf(project, `n${this.minute}`));
      if (random() < 0.5) value.projectCustomName = `c${this.minute}`;
      return ["projects", "project.update", { kind: "upsert", project: value, ...place() }];
    }
    if (kind === "scripts") {
      const scripts = [scriptOf(`s${this.minute}`)];
      const known = this.kinds.workspaces.get(workspace);
      if (known) this.put("workspaces", workspace, { ...known.value, scripts });
      return ["scripts", "script_status_update", { workspaceId: workspace, scripts }];
    }
    if (random() < 0.25) {
      this.drop(kind, workspace);
      const more = {};
      if (random() < 0.3) more.emptyProject = projectOf(project, `e${this.minute}`);
      if (random() < 0.2) more.removedProjectId = pick(["p0", "p1", "p2"]);
      return ["workspaces", "workspace_update", { kind: "remove", id: workspace, ...more, ...place() }];
    }
    const value = workspaceOf(workspace, random() < 0.1 ? null : project, `n${this.minute}`);
    this.put(kind, workspace, value);
    return ["workspaces", "workspace_update", { kind: "upsert", workspace: value, ...place() }];
  }

  /** All of a kind, or what is new after a place. */
  list(kind, sync) {
    const all = [...this.kinds[kind].values()];
    if (!sync) return { entries: all.map(({ value }) => value) };
    const generation = `g${this.generation}`;
    const answer = { generation, headSeq: this.seq, mode: "snapshot", removals: [] };
    if (sync.generation !== generation || this.random() < 0.2) return { entries: all.map(({ value }) => value), sync: answer };
    const isNew = (seq) => seq > sync.afterSeq;
    answer.mode = "changes";
    answer.removals = [...this.gone[kind]].filter(([, seq]) => isNew(seq)).map(([id, seq]) => ({ id, seq }));
    return { entries: all.filter(({ seq }) => isNew(seq)).map(({ value }) => value), sync: answer };
  }
}

const sorted = (lines) => [...lines].sort().join(" ");

async function play(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  Object.assign(clock, { steady: 0, slept: 0 });
  clock.timers.clear();
  const serverId = `srv_${seed}`;
  const world = new World(random);
  for (let count = random() * 12; count > 0; count -= 1) world.change();

  let sent = [];
  const sockets = [];
  const requests = [];
  const numbers = new Map();
  /** Who listens to what on the current connection. */
  let listeners = {};
  let pages = new Map();
  const features = {
    ownedSubscriptions: true, workspaceMultiplicity: true, projectList: random() < 0.85,
    directorySync: random() < 0.85, backgroundWorkspaces: random() < 0.5,
  };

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
        numbers.set(requestId, numbers.size);
        requests.push({ ...request, id: requestId, socket: number });
        sent.push(request);
      },
    };
    sockets.push(socket);
    return socket;
  };
  const client = new DaemonClient({
    url: "ws://daemon.example/ws", clientId: "test", clientType: "cli", webSocketFactory: openSocket,
    livenessHeartbeat: false, logger: { debug() {}, info() {}, warn() {}, error() {} },
  });

  let agents = "waiting";
  const directory = new DirectorySync(serverId, {
    markAgentLoading: () => (agents = "loading"),
    markAgentReady: () => (agents = "ready"),
    markAgentError: () => (agents = "failed"),
  });
  const store = useSessionStore.getState();
  store.initializeSession(serverId, client, 1);
  let connections = 0;
  client.subscribeConnectionStatus(({ status }) => {
    const isOn = status === "connected";
    if (isOn) {
      connections += 1;
      store.updateSessionServerInfo(serverId, { serverId, hostname: null, version: null, features });
    }
    directory.connectionChanged({
      client, status: isOn ? "online" : "offline", source: { clientGeneration: 1, connectionEpoch: connections },
    });
  });

  const screen = {};
  let isWanted = false;
  /** The original goes on with a refresh that nobody wants any more. This one does not. */
  const isBusy = () => directory.demandRefresh !== null || directory.agentTransactions.current || directory.workspaceTransactions.current;
  const pending = [];
  /** What the last archive of each workspace hid. */
  const hidden = new Map();
  const last = () => sockets.length - 1;
  const isOpen = () => sockets.length > 0 && sockets[last()].readyState < 2;
  const greeted = () => isOpen() && sockets[last()].readyState === 1;
  const waiting = () => requests.filter((one) => !one.answered && one.socket === last());
  const say = (type, payload) => ({ act: "say", socket: last(), text: session({ type, payload }) });

  const answer = (request) => {
    request.answered = true;
    const payload = { requestId: request.id };
    if (request.type === "subscription.release.request") {
      return say("subscription.release.response", { ...payload, subscriptionId: request.subscriptionId });
    }
    if (random() < 0.06) return say("rpc_error", { ...payload, error: "not now", code: "busy" });
    const answers = {
      "session.events.set_subscription.request": "session.events.set_subscription.response",
      "project.list.request": "project.list.response",
      fetch_agents_request: "fetch_agents_response",
      fetch_workspaces_request: "fetch_workspaces_response",
    };
    const type = answers[request.type];
    if (random() < 0.01) return say(type, { ...payload, entries: 7 });
    const listen = (kind) => {
      payload.subscriptionId = `${kind}-${numbers.get(request.id)}`;
      listeners[kind] = payload.subscriptionId;
    };
    if (request.type === "session.events.set_subscription.request") {
      listen(request.events[0] === "project.update" ? "projects" : "scripts");
      return say(type, payload);
    }
    if (request.type === "project.list.request") {
      const { entries, sync } = world.list("projects", request.sync);
      return say(type, { ...payload, projects: entries, ...(sync ? { sync } : {}) });
    }
    const kind = request.type === "fetch_agents_request" ? "agents" : "workspaces";
    if (request.subscribe) listen(kind);
    const cursor = request.page.cursor;
    const { entries, sync } = cursor ? pages.get(cursor) : world.list(kind, request.sync);
    const size = pick([1, 2, 100]);
    const rest = entries.slice(size);
    const next = rest.length > 0 ? `c${numbers.get(request.id)}` : null;
    if (next) pages.set(next, { entries: rest, sync: sync && { ...sync, removals: [] } });
    Object.assign(payload, {
      entries: entries.slice(0, size), pageInfo: { hasMore: next !== null, nextCursor: next, prevCursor: null },
      ...(request.sync && sync ? { sync } : {}),
    });
    if (kind === "workspaces" && random() < 0.3) payload.emptyProjects = [projectOf(pick(["p1", "p3"]), "empty")];
    return say(type, payload);
  };
  const tellNews = () => {
    const [kind, type, payload] = world.change();
    const subscriptionId = listeners[kind];
    // Some get lost on the way.
    if (!subscriptionId || random() < 0.05) return { act: "wait", time: 0 };
    return say(type, { subscriptionId, ...payload });
  };

  const ACTS = [
    [1, () => true, () => ({ act: "wait", time: pick([200, 2300, 9900, 31_000]) })],
    [3, () => !client.isConnected, () => ({ act: "connect" })],
    [8, () => isOpen() && sockets[last()].readyState === 0, () => ({ act: "opened", socket: last() })],
    [15, () => greeted() && !client.isConnected, () => ({
      act: "say", socket: last(),
      text: session({ type: "status", payload: { status: "server_info", serverId, hostname: null, version: null, features } }),
    })],
    [isWanted ? 0 : 4, () => !isWanted, () => ({ act: "want", wanted: true })],
    [0.2, () => isWanted && !isBusy(), () => ({ act: "want", wanted: false })],
    [0.7, () => isWanted && client.isConnected, () => ({ act: "refresh" })],
    [16, () => client.isConnected && waiting().length > 0, () => answer(pick(waiting()))],
    [10, () => client.isConnected, tellNews],
    [1, () => true, () => (world.change(), { act: "wait", time: 0 })],
    [1.5, () => true, () => ({ act: "intend", workspace: pick(["w0", "w1", "w2"]), undo: random() < 0.5 })],
    [1.5, () => pending.length > 0, () => ({ act: "settle", number: Math.floor(random() * pending.length), agreed: random() < 0.5 })],
    [0.5, isOpen, () => ({ act: "closed", socket: last(), code: 1006, reason: "" })],
  ];
  const perform = (step) => {
    const socket = sockets[step.socket];
    switch (step.act) {
      case "wait": return clock.advance(step.time);
      case "connect": return void client.connect().catch(() => {});
      case "want":
        isWanted = step.wanted;
        return directory.setDemand(screen, isWanted);
      case "refresh": return void directory.refreshDemand().catch(() => {});
      // What the app does around the requests to archive a workspace and to undo that.
      case "intend": {
        const workspace = { serverId, workspaceId: step.workspace };
        if (step.undo) {
          const undo = intents.markWorkspaceArchiveUndoPending(workspace);
          const before = hidden.get(step.workspace);
          if (before) directory.acceptWorkspaces([before]);
          pending.push({ intent: undo, workspace: step.workspace });
        } else {
          const row = useSessionStore.getState().sessions[serverId].workspaces.get(step.workspace);
          if (row) hidden.set(step.workspace, row);
          pending.push({ intent: intents.markWorkspaceArchivePending(workspace), workspace: step.workspace, row });
          directory.removeWorkspace(step.workspace);
        }
        return;
      }
      case "settle": {
        const { intent, workspace, row } = pending[step.number];
        if (step.agreed && intent.kind === "archive") return;
        const isCurrent = intents.isWorkspaceArchiveIntentCurrent(intent);
        if (intent.kind === "undo" && !step.agreed && isCurrent) directory.removeWorkspace(workspace);
        intents.settleWorkspaceArchiveIntent(intent);
        if (intent.kind === "archive" && isCurrent && row) directory.acceptWorkspaces([row]);
        return;
      }
      case "opened":
        socket.readyState = 1;
        return socket.emit("open");
      case "closed":
        socket.readyState = 3;
        listeners = {};
        return socket.emit("close", { code: step.code, reason: step.reason });
      case "say": return socket.emit("message", { data: step.text });
    }
  };
  /** What an app can see, in words that both clients have. */
  const describe = () => {
    const known = useSessionStore.getState().sessions[serverId];
    const agent = (one) => [
      one.id, one.updatedAt.toISOString(), one.title, one.workspaceId ?? "", one.lastUsage?.inputTokens ?? "",
      one.sessionMetrics?.[0]?.value ?? "", one.projectPlacement ? one.projectPlacement.projectName : "nowhere",
    ].join("|");
    const workspace = (one) => [
      one.id, one.name, one.projectId ?? "", one.projectDisplayName ?? "", one.projectCustomName ?? "",
      one.scripts.map(({ scriptName }) => scriptName).join(),
    ].join("|");
    const project = (one) => [one.projectId, one.projectDisplayName, one.projectCustomName ?? ""].join("|");
    return {
      agents: sorted([...known.agents.values()].map(agent)),
      workspaces: sorted([...known.workspaces.values()].map(workspace)),
      projects: sorted([...known.projects.values()].map(project)),
      progress: agents,
    };
  };

  const steps = [];
  for (let count = 0; count < 80; count += 1) {
    const able = ACTS.filter(([, makesSense]) => makesSense());
    let place = random() * able.reduce((sum, [weight]) => sum + weight, 0);
    const [, , make] = able.find(([weight]) => (place -= weight) < 0) ?? able.at(-1);
    const step = make();
    const kept = { ...step };
    // The IDs of requests are random, so the story keeps their numbers instead.
    if (step.text) for (const [id, number] of numbers) kept.text = kept.text.replaceAll(id, `request-${number}`);
    sent = [];
    await perform(step);
    await settle();
    // The original gathers updates of workspaces for a moment.
    await clock.advance(1);
    steps.push({ ...kept, sent: [...sent], ...describe() });
  }
  directory.dispose();
  store.clearSession(serverId);
  return { seed, steps };
}

const first = Number(values.seed);
const stories = [];
for (let count = 0; count < Number(values.stories); count += 1) stories.push(await play(first * 100_000 + count));
writeFileSync(file, `${stories.map((story) => JSON.stringify(story)).join("\n")}\n`);
const steps = stories.flatMap((story) => story.steps);
console.log(`${stories.length} stories, ${steps.length} steps, ${steps.flatMap(({ sent }) => sent).length} requests`);
process.exit(0);
