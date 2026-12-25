// Plays random stories to the original client, and writes down what it did. The Rust client then
// has to do the same: see paseo-client/tests/original.rs.
//
//   node record.mjs <file> [--stories 100] [--seed 1] [--lists | --files]
//
// With --lists, the stories are about the lists that the daemon keeps in sync, and with --files about
// reading files.
//
// The daemon, the network and the clock are all played, so nothing here takes real time.

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { clock, playTheClock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" }, lists: { type: "boolean" }, files: { type: "boolean" } },
});

playTheClock();
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { DaemonClient } = await import(pathToFileURL(require.resolve("@getpaseo/client/internal/daemon-client")));

const { AgentQueueCollection } = await import(pathToFileURL(require.resolve("@getpaseo/client")));

const session = (message) => JSON.stringify({ type: "session", message });
const directory = { self: { serverId: "srv_test", label: "Test" }, hosts: [] };

/** What a daemon can say. `request` and `name` stand for a request and a subscription. */
const SAYINGS = {
  welcome: () =>
    session({
      type: "status",
      payload: {
        status: "server_info", serverId: "srv_test", hostname: null, version: null,
        features: { binaryChunkingV1: true, ownedSubscriptions: true },
      },
    }),
  pong: () => JSON.stringify({ type: "pong" }),
  reject: ({ reason }) => JSON.stringify({ type: "hello.rejected", reason, accepts: ["password"] }),
  answer: ({ request, name }) =>
    session({ type: "hosts.list.response", payload: { requestId: request, subscriptionId: name, directory } }),
  incomplete: ({ request }) => session({ type: "hosts.list.response", payload: { requestId: request, directory } }),
  broken: ({ request }) => session({ type: "hosts.list.response", payload: { requestId: request, directory: 7 } }),
  refuse: ({ request }) =>
    session({ type: "rpc_error", payload: { requestId: request, error: "not now", code: "busy" } }),
  released: ({ request, name }) =>
    session({ type: "subscription.release.response", payload: { requestId: request, subscriptionId: name } }),
  update: ({ name }) => session({ type: "hosts.changed", payload: { subscriptionId: name, directory } }),
  nonsense: () => "not json",
};

/** The queue of an agent, as a daemon knows it. */
class Queue {
  epoch = 1;
  head = 0;
  held = { seq: 0, value: false };
  items = new Map();
  gone = new Map();
  made = 0;

  constructor(agent) {
    this.agent = agent;
  }

  change(random) {
    this.head += 1;
    const ids = [...this.items.keys()];
    const id = ids[Math.floor(random() * ids.length)];
    const kind = random();
    if (kind < 0.15) this.held = { seq: this.head, value: !this.held.value };
    else if (id && kind < 0.4) {
      this.items.delete(id);
      this.gone.set(id, this.head);
    } else if (id && kind < 0.5) this.items.get(id).seq = this.head;
    else {
      const next = this.nextId();
      this.made += 1;
      const value = {
        id: next, seq: this.made, enqueuedAt: "2026-01-01T00:00:00.000Z", text: "", sender: { kind: "user" },
        held: false, state: "queued",
      };
      this.items.set(next, { seq: this.head, value });
    }
  }

  nextId() {
    return `m${this.made + 1}`;
  }

  startOver() {
    this.epoch += 1;
    this.head = 1;
    this.held.seq = 1;
    this.gone.clear();
    for (const item of this.items.values()) item.seq = 1;
  }

  snapshot() {
    return { items: [...this.items.values()], meta: { held: this.held.value } };
  }

  delta(after, until = this.head) {
    const isIn = (seq) => seq > after && seq <= until;
    return {
      upserts: [...this.items.values()].filter(({ seq }) => isIn(seq)),
      removals: [...this.gone].filter(([, seq]) => isIn(seq)).map(([id, seq]) => ({ id, seq })),
      ...(isIn(this.held.seq) ? { meta: { held: this.held.value } } : {}),
    };
  }
}

async function play(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  Object.assign(clock, { steady: 0, slept: 0 });
  clock.timers.clear();

  let did = [];
  const say = (line) => did.push(`${clock.steady} ${line}`);
  const sockets = [];
  const requests = [];
  const numbers = new Map();
  const names = [];
  const subscriptions = [];

  const openSocket = () => {
    const number = sockets.length;
    const listeners = { open: new Set(), close: new Set(), error: new Set(), message: new Set() };
    const socket = {
      readyState: 0,
      open: true,
      emit: (event, value) => [...listeners[event]].forEach((listener) => listener(value)),
      addEventListener: (event, listener) => listeners[event].add(listener),
      removeEventListener: (event, listener) => listeners[event].delete(listener),
      close(_code, reason) {
        if (!socket.open) return;
        socket.open = false;
        say(`${number} close ${reason}`);
      },
      send(json) {
        const message = JSON.parse(json);
        if (message.type !== "session") return say(`${number} send ${message.type}`);
        const { type, requestId, subscriptionId, args, subscribe, sync, ...rest } = message.message;
        if (!numbers.has(requestId)) numbers.set(requestId, numbers.size);
        requests.push({ socket: number, id: requestId, type, name: subscriptionId, open: true, args, subscribe, sync });
        if (rest.path) Object.assign(requests.at(-1), rest);
        const wants = [rest.path, rest.mode, rest.acceptBinary && "bytes", rest.maxBytes, rest.ifRevision];
        const about = [...wants, subscriptionId, args?.agentId, subscribe && "subscribes", sync && `${sync.epoch}/${sync.afterSeq}`];
        say([number, "send", type, numbers.get(requestId), ...about.filter(Boolean)].join(" "));
      },
    };
    sockets.push(socket);
    say(`${number} open`);
    return socket;
  };

  const heartbeat = random() < 0.9;
  const client = new DaemonClient({
    url: "ws://daemon.example/ws",
    clientId: "test",
    clientType: "cli",
    webSocketFactory: openSocket,
    livenessHeartbeat: heartbeat,
    logger: { debug() {}, info() {}, warn() {}, error() {} },
  });
  client.subscribeConnectionStatus((state) => {
    const { status } = state;
    if (status === "connecting") say(`state connecting ${state.attempt}`);
    else if (status === "disconnected") {
      const wait = state.nextRetryAt ? new Date(state.nextRetryAt).getTime() - Date.now() : "for good";
      say(`state disconnected ${wait}: ${state.reason}`);
    } else say(`state ${status}`);
  });
  const report = (name, promise, show = () => "ok") =>
    void promise.then(
      (value) => say(`${name} ${show(value)}`),
      (error) => say(`${name} failed: ${error.message}`),
    );

  // Each act says whether it makes sense now, how often it comes, and what it does.
  const last = () => sockets.length - 1;
  const isOpen = () => sockets.length > 0 && sockets[last()].open;
  const waiting = (type) => requests.filter((one) => one.open && one.type === type && one.socket === last());
  let asked = 0;
  let measured = 0;
  const speak = (saying, about = {}) => ({ act: "say", socket: last(), text: SAYINGS[saying](about) });
  const answerTo = (type, make) => {
    const request = pick(waiting(type));
    request.open = false;
    return make(request);
  };
  const newName = () => {
    names.push(`s${names.length}`);
    return names.at(-1);
  };
  const connecting = () => isOpen() && sockets[last()].readyState === 0;
  const greeted = () => isOpen() && sockets[last()].readyState === 1;
  const list = "hosts.list.request";
  const release = "subscription.release.request";
  const queues = [new Queue("a0"), new Queue("a1")];
  const followed = [];
  const overlays = [];
  const sync = "agent.queue.sync.request";
  let reads = 0;
  /** Subscriptions to queues that the daemon knows: what it sent last to each. */
  const live = () => queues.filter((queue) => queue.sent?.socket === last());
  const nothing = () => ({ act: "wait", time: 0 });
  const speakSync = (type, payload) => ({ act: "say", socket: last(), text: session({ type, payload }) });
  const answerSync = (request, fault) => {
    const queue = queues.find(({ agent }) => agent === request.args.agentId);
    const payload = { requestId: request.id, error: null };
    if (fault === "error") return speakSync("agent.queue.sync.response", { ...payload, error: "no such agent" });
    if (fault === "rpc") return speak("refuse", { request: request.id });
    if (fault === "broken") return speakSync("agent.queue.sync.response", { ...payload, sync: 7 });
    const epoch = `e${queue.epoch}`;
    const after = request.sync?.epoch === epoch ? request.sync.afterSeq : null;
    let headSeq = queue.head;
    if (after !== null && random() < 0.7) {
      if (queue.head > after && random() < 0.3) headSeq = after + Math.floor(random() * (queue.head - after));
      Object.assign(payload, { sync: { mode: "changes", epoch, headSeq }, delta: queue.delta(after, headSeq) });
      if (headSeq < queue.head) payload.sync.hasNewer = true;
    } else {
      const reason = after === null ? "epoch_changed" : "cursor_expired";
      Object.assign(payload, { sync: { mode: "snapshot", epoch, headSeq, reason }, snapshot: queue.snapshot() });
    }
    if (request.subscribe && fault !== "nameless") {
      payload.subscriptionId = newName();
      queue.sent = { name: payload.subscriptionId, socket: last(), epoch, seq: headSeq };
    }
    if (fault === "empty") delete payload.snapshot, delete payload.delta;
    if (fault === "placeless") delete payload.sync;
    return speakSync("agent.queue.sync.response", payload);
  };
  const updateSync = (queue) => {
    if (random() < 0.08) queue.startOver();
    else queue.change(random);
    const epoch = `e${queue.epoch}`;
    const before = queue.sent.epoch === epoch ? queue.sent.seq : 0;
    const { name } = queue.sent;
    Object.assign(queue.sent, { epoch, seq: queue.head });
    // Some get lost on the way.
    if (random() < 0.2) return nothing();
    const update = { subscriptionId: name, epoch, prevSeq: before, seq: queue.head, event: queue.delta(before) };
    return speakSync("agent.queue.update", update);
  };
  const changeOverlay = (act, kind) => ({ act, number: overlays.indexOf(pick(overlays)), ...kind });
  const LIST_ACTS = [
    [1.5, () => true, () => ({ act: "wait", time: pick([200, 1000, 2300, 9900, 31_000, 61_000]) })],
    [3, () => !client.isConnected, () => ({ act: "connect" })],
    [0.2, () => true, () => ({ act: "look" })],
    [8, connecting, () => ({ act: "opened", socket: last() })],
    [12, () => greeted() && !client.isConnected, () => speak("welcome")],
    [3, greeted, () => speak("pong")],
    [2, () => followed.filter((one) => one.stop).length < 4, () => ({ act: "follow", agent: pick(queues).agent })],
    [0.7, () => followed.length > 0, () => ({ act: "unfollow", number: Math.floor(random() * followed.length) })],
    [0.5, () => true, () => ({ act: "retry", agent: pick(queues).agent })],
    [0.7, () => true, () => ({ act: "read", number: reads++, agent: pick(queues).agent })],
    [1.5, () => true, () => {
      const queue = pick(queues);
      const adds = random() < 0.6;
      const id = adds ? pick([queue.nextId(), `x${overlays.length}`]) : (pick([...queue.items.keys()]) ?? "m1");
      return { act: "overlay", agent: queue.agent, adds, id, settles: random() < 0.8 };
    }],
    [1.5, () => overlays.length > 0, () => changeOverlay("agree")],
    [0.5, () => overlays.length > 0, () => changeOverlay("undo")],
    [9, () => greeted() && waiting(sync).length > 0, () => answerTo(sync, (request) => answerSync(request))],
    [1, () => greeted() && waiting(sync).length > 0, () => answerTo(sync, (request) => answerSync(request, pick(
      ["error", "rpc", "broken", "empty", "placeless", "nameless"])))],
    [1, () => greeted() && waiting(release).length > 0, () => answerTo(release, ({ id, name }) => speak("released", { request: id, name }))],
    [7, () => greeted() && live().length > 0, () => updateSync(pick(live()))],
    [0.7, () => greeted() && live().length > 0, () => {
      const { sent, head } = pick(live());
      const update = { subscriptionId: sent.name, epoch: "e99", prevSeq: 0, seq: head + 1, event: { upserts: [], removals: [] } };
      return speakSync("agent.queue.update", update);
    }],
    [0.6, () => true, () => (pick(queues).change(random), nothing())],
    [0.4, isOpen, () => ({ act: "closed", socket: last(), code: 1006, reason: "" })],
  ];
  const explore = "file_explorer_request";
  const isText = () => random() < 0.6;
  /** What the daemon sends of each file: its pieces, and what it says before them. */
  const sending = [];
  const FILE_ACTS = [
    [1.5, () => true, () => ({ act: "wait", time: pick([200, 1000, 9900, 31_000, 61_000]) })],
    [3, () => !client.isConnected, () => ({ act: "connect" })],
    [8, connecting, () => ({ act: "opened", socket: last() })],
    [12, () => greeted() && !client.isConnected, () => speak("welcome")],
    [3, greeted, () => speak("pong")],
    [4, () => true, () => ({
      act: "read_file", number: reads++, path: pick(["a.txt", "b.png"]),
      ...(random() < 0.3 ? { at_most: pick([0, 3, 8]) } : {}),
      ...(random() < 0.3 ? { patience: pick([0, 5000]) } : {}),
      ...(random() < 0.3 ? { unless: "r1" } : {}),
    })],
    [1, () => true, () => ({ act: "list_folder", number: reads++, path: pick(["src", "gone"]) })],
    [6, () => greeted() && waiting(explore).length > 0, () => {
      const request = pick(waiting(explore));
      const pieces = Array.from({ length: Math.floor(random() * 4) }, () => "x".repeat(Math.floor(random() * 5)));
      const size = pieces.join("").length + (random() < 0.15 ? 1 : 0);
      const about = {
        mime: pick(["text/plain", "image/png", "application/json", "application/zip"]), size,
        encoding: isText() ? "utf-8" : "binary", modifiedAt: "2026-01-01T00:00:00.000Z",
        ...(random() < 0.7 ? { revision: pick(["r1", "r2"]) } : {}),
      };
      sending.push({ request, socket: last(), pieces });
      return { act: "bytes", socket: last(), kind: 0x10, request: request.id, content: JSON.stringify(about) };
    }],
    [14, () => greeted() && sending.some(({ socket }) => socket === last()), () => {
      const one = pick(sending.filter(({ socket }) => socket === last()));
      const piece = one.pieces.shift();
      if (piece !== undefined) return { act: "bytes", socket: last(), kind: 0x11, request: one.request.id, content: piece };
      sending.splice(sending.indexOf(one), 1);
      one.request.open = false;
      return { act: "bytes", socket: last(), kind: 0x12, request: one.request.id, content: "" };
    }],
    [0.3, greeted, () => ({ act: "bytes", socket: last(), kind: pick([0x10, 0x11, 0x12]), request: "stranger", content: "" })],
    [3, () => greeted() && waiting(explore).length > 0, () => answerTo(explore, (request) => {
      const isList = request.mode === "list";
      const about = { modifiedAt: "2026-01-01T00:00:00.000Z", size: 3 };
      const file = pick([
        { kind: "text", encoding: "utf-8", content: "aé" }, { kind: "image", encoding: "base64", content: "AP8Q" },
        { kind: "binary", encoding: "none" }, { kind: "text", encoding: "utf-8", content: "", mimeType: "text/plain", revision: "r1" },
      ]);
      const entries = [{ name: "a", path: "src/a", kind: "file", ...about }, { name: "b", path: "src/b", kind: "directory", ...about }];
      const payload = {
        requestId: request.id, cwd: "/repo", path: request.path, mode: isList ? "list" : "file", directory: null, file: null, error: null,
        ...pick([
          { error: "ENOENT" }, {}, { error: "" },
          isList ? { directory: { path: "src", entries } } : { file: { path: "/repo/a", ...about, ...file } },
          isList ? { directory: { path: "src", entries: [] } } : { notModified: true, ...pick([{}, { ...about, revision: "r1", mimeType: "text/plain", kind: "text" }]) },
        ]),
      };
      return speakSync("file_explorer_response", payload);
    })],
    [0.4, () => greeted() && waiting(explore).length > 0, () => answerTo(explore, ({ id }) => speak("refuse", { request: id }))],
    [0.2, () => greeted() && waiting(explore).length > 0, () => answerTo(explore, ({ id }) =>
      speakSync("file_explorer_response", { requestId: id, cwd: 7 }))],
    [0.4, isOpen, () => ({ act: "closed", socket: last(), code: 1006, reason: "" })],
  ];
  const queueOf = (agent) => client.sync(AgentQueueCollection, { agentId: agent });
  const describe = ({ items, meta }) => `${items.map(({ id, seq }) => `${id}:${seq}`).join(",")};${meta.held}`;
  const ACTS = values.lists ? LIST_ACTS : values.files ? FILE_ACTS : [
    [4, () => true, () => ({ act: "wait", time: pick([200, 700, 2300, 4900, 5100, 9900, 14_900, 15_100, 31_000]) })],
    [1, () => true, () => ({ act: "sleep", time: pick([1500, 4000, 60_000]) })],
    [sockets.length ? 0.5 : 3, () => !client.isConnected, () => ({ act: "connect" })],
    [2, () => true, () => ({ act: "look" })],
    [0.3, () => true, () => ({ act: "pause" })],
    [0.6, () => true, () => ({ act: "resume" })],
    [0.05, () => true, () => ({ act: "end" })],
    [2, () => true, () => ({ act: "ask", number: asked++ })],
    [1.5, () => true, () => ({ act: "subscribe", number: subscriptions.length })],
    [1, () => subscriptions.length > 0, () => ({ act: "unsubscribe", number: Math.floor(random() * subscriptions.length) })],
    [1, () => client.isConnected, () => ({ act: "measure", number: measured++, time: pick([900, 5000, 20_000]) })],
    [6, connecting, () => ({ act: "opened", socket: last() })],
    [8, () => greeted() && !client.isConnected, () => speak("welcome")],
    [0.2, () => greeted() && !client.isConnected, () => speak("reject", { reason: pick(["password_required", "moved"]) })],
    [0.1, greeted, () => speak("welcome")],
    [3, greeted, () => speak("pong")],
    [0.2, greeted, () => speak("nonsense")],
    [3, () => greeted() && waiting(list).length > 0, () => answerTo(list, ({ id }) => speak("answer", { request: id, name: newName() }))],
    [0.5, () => greeted() && waiting(list).length > 0, () => answerTo(list, ({ id }) => speak(pick(["incomplete", "broken", "refuse"]), { request: id }))],
    [1, () => greeted() && waiting(release).length > 0, () => answerTo(release, ({ id, name }) => speak("released", { request: id, name }))],
    [0.2, () => greeted() && waiting(release).length > 0, () => answerTo(release, ({ id }) => speak("refuse", { request: id }))],
    [2, () => greeted() && names.length > 0, () => speak("update", { name: pick(names) })],
    [0.8, isOpen, () => ({ act: "closed", socket: last(), ...pick([
      { code: 1006, reason: "" }, { code: 1001, reason: " bye " }, { code: 4002, reason: "no key" },
      { code: 4003, reason: "Incompatible protocol version" }, { code: 4401, reason: "Incorrect password" },
      { code: 1006, reason: "" }, { code: 1006, reason: "" }, { code: 1011, reason: "crash" },
    ]) })],
    [0.5, isOpen, () => ({ act: "failed", socket: last(), reason: pick(["", "read ECONNRESET"]) })],
    // What an earlier socket still says.
    [0.3, () => sockets.length > 1, () => ({ ...speak("pong"), socket: last() - 1 })],
  ];

  const perform = async (step) => {
    const socket = sockets[step.socket];
    switch (step.act) {
      case "wait": return clock.advance(step.time);
      case "sleep": return void (clock.slept += step.time);
      case "connect": return report("connect", client.connect());
      case "look": return client.ensureConnected({ verify: true });
      case "pause": return client.setReconnectEnabled(false);
      case "resume": return client.setReconnectEnabled(true);
      case "end": return void client.close();
      case "ask":
        return report(`answer ${step.number}`, client.sendCorrelatedSessionRequest({
          message: { type: list }, responseType: "hosts.list.response",
        }));
      case "subscribe": {
        const name = `subscription ${step.number}`;
        const one = client.observe("hosts.list.response", { type: list, observe: true });
        subscriptions.push(one);
        one.ready.catch(() => {});
        one.subscribe({
          snapshot: ({ subscriptionId }) => say(`${name} starts ${subscriptionId}`),
          update: ({ payload }) => say(`${name} update ${payload.subscriptionId}`),
          error: () => say(`${name} ends`),
        });
        return;
      }
      case "unsubscribe": return void subscriptions[step.number].release().catch(() => {});
      case "measure":
        return report(`measure ${step.number}`, client.measureLatency({ timeoutMs: step.time }), String);
      case "follow": {
        const store = queueOf(step.agent);
        const name = `list ${followed.length}`;
        let told;
        const tell = () => {
          const { status, data, error, pending } = store.getSnapshot();
          const shown = [name, status, data ? describe(data) : "nothing", error ? "failed" : "", [...pending].sort()].join(" ");
          if (shown !== told) say((told = shown));
        };
        const one = {};
        followed.push(one);
        tell();
        one.stop = store.subscribe(tell);
        return;
      }
      case "unfollow": {
        const one = followed[step.number];
        one.stop?.();
        one.stop = undefined;
        return;
      }
      case "retry": return queueOf(step.agent).retry();
      case "read": return report(`read ${step.number}`, queueOf(step.agent).read().then(describe, () => "failed"), String);
      case "overlay": {
        const { id, adds } = step;
        const by = (state, byId, held) => ({
          items: [...byId.values()].sort((left, right) => left.seq - right.seq), byId, meta: { held },
        });
        const add = (state) => {
          if (state?.byId.has(id)) return state;
          const seq = 1 + Math.max(0, ...(state?.items ?? []).map((item) => item.seq));
          return by(state, new Map([...(state?.byId ?? []), [id, { id, seq }]]), false);
        };
        const remove = (state) => {
          if (!state?.byId.has(id)) return state;
          return by(state, new Map([...state.byId].filter(([other]) => other !== id)), state.meta.held);
        };
        overlays.push(queueOf(step.agent).optimistic({
          ...(adds ? { key: id } : {}),
          apply: adds ? add : remove,
          ...(step.settles ? { settled: (state) => state.byId.has(id) === adds } : {}),
        }));
        return;
      }
      case "agree": return overlays[step.number].commit();
      case "undo": return overlays[step.number].rollback();
      case "read_file":
        return report(`file ${step.number}`, client.readFileConditional("/repo", step.path, {
          maxBytes: step.at_most, timeout: step.patience, ifRevision: step.unless,
        }), ({ status, bytes, kind, mime, size, path, modifiedAt, revision }) => [
          status, kind, mime, size, path, modifiedAt || "-", revision || "-", bytes ? [...bytes].join(",") : "nothing",
        ].join(" "));
      case "list_folder":
        return report(`folder ${step.number}`, client.listDirectory("/repo", step.path), ({ path, entries }) =>
          [path, ...entries.map((entry) => `${entry.path}:${entry.kind}:${entry.size}`)].join(" "));
      case "bytes": {
        const encoder = new TextEncoder();
        const [id, content] = [encoder.encode(step.request), encoder.encode(step.content)];
        const length = step.kind === 0x10 ? [content.length >> 8, content.length & 255] : [];
        return socket.emit("message", { data: new Uint8Array([step.kind, id.length, ...id, ...length, ...content]) });
      }
      case "opened":
        socket.readyState = 1;
        return socket.emit("open");
      case "closed":
        socket.readyState = 3;
        socket.open = false;
        return socket.emit("close", { code: step.code, reason: step.reason });
      case "failed": return socket.emit("error", step.reason ? new Error(step.reason) : {});
      case "say": return socket.emit("message", { data: step.text });
    }
  };

  const steps = [];
  for (let count = 0; count < 60; count += 1) {
    const able = ACTS.filter(([, makesSense]) => makesSense());
    let place = random() * able.reduce((sum, [weight]) => sum + weight, 0);
    const [, , make] = able.find(([weight]) => (place -= weight) < 0) ?? able.at(-1);
    const step = make();
    // The IDs of requests are random, so the story keeps their numbers instead.
    if (step.text) for (const [id, number] of numbers) step.shown = (step.shown ?? step.text).replaceAll(id, `request-${number}`);
    did = [];
    await perform(step);
    await settle();
    const { shown, ...kept } = step;
    if (shown) kept.text = shown;
    if (numbers.has(kept.request)) kept.request = `request-${numbers.get(kept.request)}`;
    steps.push({ ...kept, did, error: client.lastError, rtt: client.getLastLivenessRttMs() });
    // Closing can wait for a daemon that is no longer there, so what comes later says little.
    if (step.act === "end") break;
  }
  return { seed, heartbeat, steps };
}

/** The first message of a client that can do what every current one can. */
async function greet() {
  let hello;
  const codec = { id: "deflate-raw", encode: (data) => data, decode: (data) => data };
  const listeners = {};
  const socket = {
    readyState: 0,
    addEventListener: (event, listener) => (listeners[event] ??= listener),
    removeEventListener() {},
    close() {},
    send: (json) => (hello = JSON.parse(json)),
  };
  const client = new DaemonClient({
    url: "ws://daemon.example/ws", clientId: "test", clientType: "cli", password: "secret", appVersion: "0.22.4",
    frameCodecs: [codec], webSocketFactory: () => socket, logger: { debug() {}, info() {}, warn() {}, error() {} },
  });
  void client.connect().catch(() => {});
  socket.readyState = 1;
  listeners.open();
  await settle();
  return hello;
}

const first = Number(values.seed);
const stories = [];
for (let count = 0; count < Number(values.stories); count += 1) stories.push(await play(first * 100_000 + count));
const lines = [await greet(), ...stories].map((story) => JSON.stringify(story));
writeFileSync(positionals[0], `${lines.join("\n")}\n`);
const acts = stories.flatMap(({ steps }) => steps);
console.log(`${stories.length} stories, ${acts.length} steps, ${acts.flatMap(({ did }) => did).length} lines`);
process.exit(0);
