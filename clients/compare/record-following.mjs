// Opens, hides and closes random chats in the original app, while agents work and the connection
// comes and goes, and writes down what it asked for and what it then showed. The Rust client has to
// do the same: see paseo-client/tests/connection/chats.rs.
//
//   node record-following.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1] [--disk]
//
// With --disk, the app keeps its chats, and starts again now and then with what it kept.

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { coverageOf, plain, sent, World } from "./chats.mjs";
import { buildApp } from "./original-app.mjs";
import { clock, playTheClock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" }, disk: { type: "boolean" },
  },
});
const [source, file] = positionals;
const require = createRequire(new URL("../../parity/package.json", import.meta.url));

const app = await buildApp(source, `
  export { DirectorySync } from "@/runtime/directory-sync";
  export { getHostRuntimeStore } from "@/runtime/host-runtime";
  export { ReplicaCache } from "@/runtime/replica-cache";
  export { selectAgentTimelineState, selectAgentUnsettledTurn, useSessionStore } from "@/stores/session-store";
  export { createTimelineReplica } from "@/timeline/viewed-timeline-sync";
  export { planTimelinePromptJump, planTimelineTailFetch } from "@/timeline/timeline-sync-plan";
  export { requestTimelineReplacement } from "@/timeline/timeline-replacement";
  export { loadOlderAgentHistory } from "@/hooks/use-load-older-agent-history";
  export * from "@/utils/agent-initialization";
`);
const { useSessionStore } = app;
const { DaemonClient } = await import(pathToFileURL(require.resolve("@getpaseo/client/internal/daemon-client")));
playTheClock();
globalThis.requestAnimationFrame = (act) => clock.set(act).id;
globalThis.cancelAnimationFrame = clock.clear;
console.warn = () => {};

const NAMES = ["a0", "a1", "a2", "a3", "a4"];
const session = (message) => JSON.stringify({ type: "session", message });
const time = (minute) => new Date(Date.UTC(2026, 0, 1, 0, minute)).toISOString();
const workspaceOf = (id) => ({
  id, projectId: "p", projectDisplayName: "p", projectRootPath: "/repo", workspaceDirectory: "/repo",
  projectKind: "git", workspaceKind: "local_checkout", name: id, status: "done", statusEnteredAt: null,
  activityAt: null, archivingAt: null, diffStat: null, scripts: [],
});

/** Connects the parts as the original does it in session-context.tsx, where a screen is needed. */
function follow(serverId, client) {
  const host = app.getHostRuntimeStore();
  const known = () => useSessionStore.getState().sessions[serverId];
  const setInitializing = (agent, value) =>
    useSessionStore.getState().setInitializingAgents(serverId, (all) => new Map(all).set(agent, value));
  const sync = host.createViewedTimelineOwner(serverId, {
    canCheckFreshness: () => client.getLastServerInfoMessage()?.features?.timelineFreshnessCheck === true,
    observe(agents, cursors) {
      const observation = client.observeTimeline(agents, { cursors });
      observation.subscribe({
        snapshot() {},
        update({ type, payload }) {
          if (type === "agent_stream") {
            const { agentId, event, timestamp, seq, epoch } = payload;
            sync.applyStreamEvent(agentId, { event, seq, epoch, timestamp: new Date(timestamp) });
          } else if (type === "agent.timeline.replacement") {
            const fetcher = { fetchAgentTimeline: (agent, request) => host.fetchAgentTimeline(serverId, agent, request) };
            void app.requestTimelineReplacement(fetcher, payload.agentId).catch(() => {});
          } else if (type === "agent.timeline.rewind") {
            const { agentId, epoch, seq, retireFromSeq } = payload;
            sync.applyStreamEvent(agentId, { event: { type: "rewind", retireFromSeq }, seq, epoch, timestamp: new Date() });
          }
        },
      });
      return observation;
    },
    readCursor(agent) {
      const chat = app.selectAgentTimelineState(known(), agent);
      return chat.status === "synced" && chat.range ? { epoch: chat.range.epoch, endSeq: chat.range.endSeq } : undefined;
    },
    async fetchPage(agent, request, options) {
      const key = app.getInitKey(serverId, agent);
      const isFirst = app.selectAgentTimelineState(known(), agent).status !== "synced";
      if (isFirst) {
        if (!app.getInitDeferred(key)) app.createInitDeferred(key, request.direction ?? "tail").promise.catch(() => {});
        setInitializing(agent, true);
      }
      try {
        const { page, outcome } = await host.fetchAgentTimelinePage(serverId, agent, request, options);
        return { hasNewer: page.hasNewer, endCursor: page.endCursor, outcome };
      } catch (error) {
        if (isFirst) {
          setInitializing(agent, false);
          app.rejectInitDeferred(key, error);
        }
        throw error;
      }
    },
    fetchLatestTail: (agent) => host.fetchAgentTimeline(serverId, agent, app.planTimelineTailFetch()),
    reportError() {},
  });
  useSessionStore.getState().setViewedTimelineSync(serverId, sync);
  sync.setActive(true);
  sync.setConnected(false);
  return sync;
}

/** Has the rows of the original's cache, in place of its database. */
function rowStore() {
  const rows = new Map();
  const keyOf = ({ serverId, kind, id }) => JSON.stringify([serverId, kind, id]);
  const of = (serverId) => [...rows.values()].filter((row) => row.serverId === serverId);
  return {
    async open() {},
    async read(serverId, kinds, ids) {
      return of(serverId).filter(({ kind, id }) => kinds.includes(kind) && (!ids || ids.includes(id)));
    },
    async readIndex() { return []; },
    async apply({ upserts, deletes }) {
      for (const key of deletes) rows.delete(keyOf(key));
      for (const row of upserts) rows.set(keyOf(row), row);
    },
    async deleteHost(serverId) { for (const row of of(serverId)) rows.delete(keyOf(row)); },
    async renameHost(from, serverId) {
      for (const row of of(from)) {
        rows.delete(keyOf(row));
        rows.set(keyOf({ ...row, serverId }), { ...row, serverId });
      }
    },
    async clear() { rows.clear(); },
  };
}

async function play(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  Object.assign(clock, { steady: 0, slept: 0 });
  clock.timers.clear();
  let serverId = `srv_${seed}`;

  /** What the daemon has. */
  const agents = new Map();
  let minute = 1;
  for (const id of NAMES) {
    const world = new World(random, id);
    await world.start();
    for (let count = random() * 12; count > 0; count -= 1) await world.tell(world.item());
    agents.set(id, { world, started: null, isNext: false, isArchived: random() < 0.1, minute });
  }
  const lastPage = pick([2, 5, 40, 40]);

  let asked = [];
  const sockets = [];
  const requests = [];
  const numbers = new Map();
  let listeners = {};
  let watches = [];
  const features = {
    ownedSubscriptions: true, workspaceMultiplicity: true, timelineFreshnessCheck: random() < 0.7,
    wholeTurnTimeline: random() < 0.7,
  };

  const pageOf = async ({ agentId, direction, cursor, limit, wholeTurns, mergeWindow }) => {
    const { world } = agents.get(agentId);
    return world.page({ direction, cursor, limit: Math.min(limit, lastPage), wholeTurns, mergeWindow });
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
        const own = { ...request, id: requestId, socket: number };
        // The daemon can read a page early and send it late.
        if (request.type === "fetch_agent_timeline_request" && random() < 0.4) own.early = pageOf(request);
        requests.push(own);
        asked.push({ requestId, request });
      },
    };
    sockets.push(socket);
    return socket;
  };
  // What reads from the disk waits until the story says that it is there.
  const cache = values.disk && new app.ReplicaCache(rowStore(), { clearLegacyCache: async () => {} });
  cache?.setHosts([serverId]);
  let reads = [];
  let readsDirectory = false;
  const later = (name) => async (...args) => {
    readsDirectory ||= name === "readDirectory";
    await new Promise((resolve) => reads.push(resolve));
    return cache[name](...args);
  };
  const now = (name) => (...args) => cache[name](...args);
  const disk = cache && {
    readDirectory: later("readDirectory"), readAgent: later("readAgent"), readWorkspace: later("readWorkspace"),
    readTimeline: later("readTimeline"), commitTimeline: now("commitTimeline"),
    commitDirectoryMutations: now("commitDirectoryMutations"), replaceDirectoryBaseline: now("replaceDirectoryBaseline"),
  };
  const noDisk = { readTimeline: async () => undefined, commitTimeline() {} };

  const host = app.getHostRuntimeStore();
  const store = useSessionStore.getState();
  const startApp = () => {
    const client = new DaemonClient({
      url: "ws://daemon.example/ws", clientId: "test", clientType: "cli", webSocketFactory: openSocket,
      livenessHeartbeat: false, logger: { debug() {}, info() {}, warn() {}, error() {} },
    });
    const directory = new app.DirectorySync(
      serverId, { markAgentLoading() {}, markAgentReady() {}, markAgentError() {} }, disk || undefined,
    );
    host.directorySyncByServer.set(serverId, directory);
    host.timelineReplicaByServer.set(serverId, app.createTimelineReplica({
      serverId, storage: disk || noDisk, prepareAgent: async (id) => disk && directory.prepareAgentRoute(id),
    }));
    store.initializeSession(serverId, client, 1);
    directory.setDemand({}, true);
    const sync = follow(serverId, client);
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
      sync.setConnected(isOn);
    });
    return { client, directory, sync };
  };
  let { client, directory, sync } = startApp();
  const stopApp = () => {
    sync.dispose();
    directory.dispose();
    store.clearSession(serverId);
  };

  const last = () => sockets.length - 1;
  const isOpen = () => sockets.length > 0 && sockets[last()].readyState < 2;
  const greeted = () => isOpen() && sockets[last()].readyState === 1;
  const waiting = () => requests.filter((one) => !one.answered && one.socket === last());
  const say = (type, payload) => ({ act: "say", socket: last(), text: session({ type, payload }) });
  const nothing = { act: "wait", time: 0 };

  const agentOf = (id) => {
    const { world, started, isNext, isArchived, minute: at } = agents.get(id);
    const { turn } = world;
    return {
      id, provider: "codex", cwd: "/repo", model: null, createdAt: time(0), updatedAt: time(at), lastUserMessageAt: null,
      status: turn ? "running" : "idle",
      capabilities: {
        supportsStreaming: true, supportsSessionPersistence: true, supportsDynamicModes: true,
        supportsMcpServers: true, supportsReasoningStream: true, supportsToolInvocations: true,
      },
      currentModeId: null, availableModes: [], persistence: null, labels: {}, workspaceId: "w", title: id,
      pendingPermissions: [],
      // Older daemons don't say it.
      ...(world.hasTurnIds ? { activeTurn: turn ? { turnId: turn.id, startedAt: started } : null } : {}),
      ...(isNext ? { nextTurnPending: true } : {}), ...(isArchived ? { archivedAt: time(at) } : {}),
    };
  };
  const active = () => NAMES.filter((id) => !agents.get(id).isArchived);

  const answer = async (request) => {
    request.answered = true;
    const payload = { requestId: request.id };
    if (request.type === "subscription.release.request") {
      watches = watches.filter(({ id }) => id !== request.subscriptionId);
      return say("subscription.release.response", { ...payload, subscriptionId: request.subscriptionId });
    }
    const isOfChats = /timeline/.test(request.type);
    if (isOfChats && random() < 0.08) return say("rpc_error", { ...payload, error: "not now", code: "busy" });
    const listen = (kind) => {
      payload.subscriptionId = `${kind}-${numbers.get(request.id)}`;
      listeners[kind] = payload.subscriptionId;
    };
    switch (request.type) {
      case "session.events.set_subscription.request":
        listen("events");
        return say("session.events.set_subscription.response", payload);
      case "project.list.request":
        return say("project.list.response", { ...payload, projects: [] });
      case "fetch_agents_request":
      case "fetch_workspaces_request": {
        const isAgents = request.type === "fetch_agents_request";
        listen(isAgents ? "agents" : "workspaces");
        const entries = isAgents ? active().map((id) => ({ agent: agentOf(id), project: null })) : [workspaceOf("w")];
        const pageInfo = { hasMore: false, nextCursor: null, prevCursor: null };
        return say(isAgents ? "fetch_agents_response" : "fetch_workspaces_response", { ...payload, entries, pageInfo });
      }
      case "agent.timeline.set_subscription.request": {
        const { agentIds, cursors } = request;
        payload.subscriptionId = `chats-${numbers.get(request.id)}`;
        payload.agentIds = agentIds;
        watches.push({ id: payload.subscriptionId, agents: agentIds });
        if (random() < 0.6) payload.agents = Object.fromEntries(agentIds.map((id) => [id, agentOf(id)]));
        if (cursors) {
          payload.timelines = {};
          for (const [id, { epoch, seq }] of Object.entries(cursors)) {
            const { epoch: own, window } = await pageOf({ agentId: id, direction: "tail", limit: 1 });
            payload.timelines[id] = own === epoch && window.maxSeq <= seq ? "current" : "behind";
          }
        }
        return say("agent.timeline.set_subscription.response", payload);
      }
      case "fetch_agent_timeline_request": {
        const page = await (request.early ?? pageOf(request));
        const agent = random() < 0.8 ? agentOf(request.agentId) : null;
        return say("fetch_agent_timeline_response", { ...page, ...payload, agent });
      }
    }
    throw new Error(`Nobody answers ${request.type}`);
  };

  /** Something happens in a chat. The daemon only tells those who watch it, and some gets lost. */
  const work = async () => {
    const id = pick(NAMES);
    const own = agents.get(id);
    const { world } = own;
    const tell = (type, payload) => {
      const watch = pick(watches.filter((one) => one.agents.includes(id)));
      if (!watch || random() < 0.06) return nothing;
      return say(type, { subscriptionId: watch.id, agentId: id, ...payload });
    };
    const chance = random();
    if (chance < 0.04) {
      const told = await world.rewind();
      if (!told) return nothing;
      return tell("agent.timeline.rewind", { epoch: told.epoch, seq: told.seq, retireFromSeq: told.event.retireFromSeq });
    }
    if (chance < 0.05) {
      await world.start();
      world.turn = null;
      return tell("agent.timeline.replacement", { epoch: `epoch-${world.epochs}` });
    }
    const event = (one, timestamp) => tell("agent_stream", { event: sent(one), timestamp });
    const { provider } = world;
    if (chance < 0.2 && !world.turn) {
      world.startTurn();
      own.started = world.now();
      own.isNext = false;
      return event({ type: "turn_started", provider, turnId: world.turn.id }, own.started);
    }
    if (chance < 0.32 && world.turn) {
      const turnId = world.turn.id;
      world.turn = null;
      world.reply = null;
      own.isNext = random() < 0.2;
      const next = own.isNext ? { nextTurnPending: true } : {};
      return event(pick([
        { type: "turn_completed", provider, turnId, ...next }, { type: "turn_completed", provider, turnId, ...next },
        { type: "turn_failed", provider, turnId, error: "x" }, { type: "turn_canceled", provider, turnId, reason: "x", ...next },
      ]), world.now());
    }
    const isPrompt = chance < 0.42;
    if (isPrompt && !world.turn) {
      world.startTurn();
      own.started = world.now();
    }
    const number = isPrompt && ++world.prompts;
    const item = isPrompt ? { type: "user_message", text: "hi", clientMessageId: `c${number}`, messageId: `m${number}` } : world.item();
    return tell("agent_stream", await world.tell(item));
  };
  const tellAgent = () => {
    const id = pick(NAMES);
    const own = agents.get(id);
    minute += 1;
    own.minute = minute;
    const subscriptionId = listeners.agents;
    const wasArchived = own.isArchived;
    if (random() < (wasArchived ? 0.4 : 0.12)) own.isArchived = !wasArchived;
    if (!subscriptionId || (wasArchived && own.isArchived)) return nothing;
    if (own.isArchived) return say("agent_update", { subscriptionId, kind: "remove", agentId: id });
    return say("agent_update", { subscriptionId, kind: "upsert", agent: agentOf(id), project: null });
  };

  let isInFront = true;
  const chatOf = (id) => app.selectAgentTimelineState(useSessionStore.getState().sessions[serverId], id);
  const some = (most) => NAMES.filter(() => random() < most / NAMES.length);
  const ACTS = [
    [1, () => true, () => ({ act: "wait", time: pick([200, 700, 700, 700, 9000]) })],
    [0.1, () => client.isConnected, () => ({ act: "wait", time: 61_000 })],
    [20, () => !client.isConnected, () => ({ act: "connect" })],
    [40, () => isOpen() && sockets[last()].readyState === 0, () => ({ act: "opened", socket: last() })],
    [60, () => greeted() && !client.isConnected, () => ({
      act: "say", socket: last(),
      text: session({ type: "status", payload: { status: "server_info", serverId, hostname: null, version: null, features } }),
    })],
    [4, () => true, () => ({ act: "show", viewer: pick(["left", "right"]), agents: some(1.3) })],
    [0.6, () => true, () => ({ act: "keep_open", agents: some(3) })],
    [1, () => true, () => ({ act: "set_in_front", is_in_front: !isInFront })],
    [2, () => true, () => ({ act: "retry", agent: pick(NAMES) })],
    [2, () => true, () => ({ act: "load_older", agent: pick(NAMES) })],
    [0.7, () => client.isConnected, () => {
      const agent = pick(NAMES);
      const { range } = chatOf(agent);
      return range ? { act: "jump", agent, epoch: range.epoch, seq: 1 + Math.floor(random() * range.endSeq) } : nothing;
    }],
    [18, () => client.isConnected && waiting().length > 0, () => answer(pick(waiting()))],
    [14, () => true, async () => {
      const told = await work();
      return client.isConnected ? told : nothing;
    }],
    [2.5, () => client.isConnected, tellAgent],
    [30, () => reads.length > 0, () => ({ act: "disk" })],
    [cache ? 1.5 : 0, () => cache, () => ({ act: "restart" })],
    // The original asks for the whole directory twice if it loses the connection while it reads that
    // from the disk. The port asks once, so this does not happen here.
    [0.6, () => isOpen() && !readsDirectory, () => ({ act: "closed", socket: last(), code: 1006, reason: "" })],
  ];
  let starts = 0;
  const perform = async (step) => {
    const socket = sockets[step.socket];
    switch (step.act) {
      case "wait": return clock.advance(step.time);
      case "disk":
        readsDirectory = false;
        while (reads.length > 0) {
          for (const read of reads.splice(0)) read();
          await settle();
        }
        return;
      case "restart": {
        stopApp();
        await cache.flush();
        await settle();
        // Nobody hears what an app says as it ends.
        asked = [];
        clock.timers.clear();
        for (const id of NAMES) app.rejectInitDeferred(app.getInitKey(serverId, id), new Error("gone"));
        for (const list of [sockets, requests, reads]) list.length = 0;
        listeners = {};
        watches = [];
        isInFront = true;
        starts += 1;
        readsDirectory = false;
        const next = `srv_${seed}_${starts}`;
        cache.reconcileServerId(serverId, next);
        await cache.flush();
        serverId = next;
        ({ client, directory, sync } = startApp());
        return;
      }
      case "connect": return void client.connect().catch(() => {});
      case "show": return sync.replaceVisibleAgentIds(step.viewer, step.agents);
      case "keep_open": return sync.replaceOpenTabAgentIds(step.agents);
      case "set_in_front":
        isInFront = step.is_in_front;
        return sync.setActive(isInFront);
      case "retry": return sync.retryVisibleAgentTimeline(step.agent);
      case "load_older": {
        const { agent } = step;
        const chat = chatOf(agent);
        const setInFlight = (value) =>
          useSessionStore.getState().setAgentTimelineOlderFetchInFlight(serverId, (all) => new Map(all).set(agent, value));
        return void app.loadOlderAgentHistory(agent, {
          client: client.isConnected ? { fetchAgentTimeline: (id, request) => host.fetchAgentTimeline(serverId, id, request) } : null,
          cursor: chat.range ?? undefined, hasOlder: chat.older === "available", setInFlight, failedMessage: "failed",
          isLoadingOlder: useSessionStore.getState().sessions[serverId].agentTimelineOlderFetchInFlight.get(agent) === true,
        });
      }
      case "jump": {
        const target = { epoch: step.epoch, seq: step.seq };
        return void host.fetchAgentTimeline(serverId, step.agent, app.planTimelinePromptJump(target)).catch(() => {});
      }
      case "opened":
        socket.readyState = 1;
        return socket.emit("open");
      case "closed":
        socket.readyState = 3;
        listeners = {};
        watches = [];
        return socket.emit("close", { code: step.code, reason: step.reason });
      case "say": return socket.emit("message", { data: step.text });
    }
  };
  /** What an app shows of a chat, in words that both clients have. */
  const describe = (id) => {
    const known = useSessionStore.getState().sessions[serverId];
    const chat = app.selectAgentTimelineState(known, id);
    const row = (item) => {
      const { kind, id: name, at, text, isStreaming, status } = plain(item);
      return [kind, name, ...(at ?? []).slice(1), text === undefined ? "" : text.length, isStreaming ?? status ?? ""].join("/");
    };
    const range = coverageOf(chat.range);
    const turn = app.selectAgentUnsettledTurn(known, id);
    const error = sync.getAgentTimelineError(id);
    return [
      `${sync.getAgentTimelineStatus(id)}${error ? ` ${error}` : ""}`,
      chat.status === "synced" ? "synced" : "new",
      range ? `${range.epoch} ${range.start}-${range.end} ${range.islands.map(([start, end]) => `${start}-${end}`)}` : "",
      `${chat.older === "available" ? "older" : ""} ${chat.newer === "available" ? "newer" : ""}`,
      known.agentTimelineOlderFetchInFlight.get(id) ? "loading" : "",
      turn ? `${turn.turnId ?? ""}@${turn.startedAt?.getTime() ?? ""}` : "",
      `${known.agentTasks.get(id)?.length ?? 0} tasks`,
      (chat.items ?? []).map(row).join(" "),
      (known.agentStreamHead.get(id) ?? []).map(row).join(" "),
    ].join(" | ");
  };

  const steps = [];
  const shown = {};
  for (let count = 0; count < 140; count += 1) {
    const able = ACTS.filter(([, makesSense]) => makesSense());
    let place = random() * able.reduce((sum, [weight]) => sum + weight, 0);
    const [, , make] = able.find(([weight]) => (place -= weight) < 0) ?? able.at(-1);
    const step = await make();
    const kept = { ...step };
    if (step.text) for (const [id, number] of numbers) kept.text = kept.text.replaceAll(id, `request-${number}`);
    asked = [];
    await perform(step);
    await settle();
    // The original draws what came at the next frame.
    await clock.advance(1);
    const chats = {};
    for (const id of NAMES) {
      const now = describe(id);
      if (now !== shown[id]) chats[id] = shown[id] = now;
    }
    // Nobody waits for the order between what is asked at once: first for lists, then for chats,
    // and then for pages of one chat after the other.
    const placeOf = ({ request: { type, agentId } }) => `${type.includes("timeline") ? 1 : 0}${agentId ?? ""}`;
    const inOrder = asked.toSorted((one, other) => (placeOf(one) < placeOf(other) ? -1 : +(placeOf(one) > placeOf(other))));
    for (const { requestId } of inOrder) numbers.set(requestId, numbers.size);
    steps.push({ ...kept, sent: inOrder.map(({ request }) => request), chats });
  }
  stopApp();
  return { seed, steps };
}

const first = Number(values.seed);
const stories = [];
for (let count = 0; count < Number(values.stories); count += 1) stories.push(await play(first * 100_000 + count));
writeFileSync(file, `${stories.map((story) => JSON.stringify(story)).join("\n")}\n`);
const steps = stories.flatMap((story) => story.steps);
console.log(`${stories.length} stories, ${steps.length} steps, ${steps.flatMap(({ sent }) => sent).length} requests`);
process.exit(0);
