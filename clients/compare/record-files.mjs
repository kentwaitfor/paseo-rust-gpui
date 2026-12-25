// Opens random files in the original app, writes to them, and changes them behind its back. Writes down
// what the app asked for and what it told a view. The Rust client has to do the same: see
// paseo-client/tests/connection/files.rs.
//
//   node record-files.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1]

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { clock, playTheClock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
playTheClock();
const { FileHandle, createDaemonFileSession } = await buildApp(source, `
  export { FileHandle } from "@/file-panels/file/handle";
  export { createDaemonFileSession } from "@/file-panels/file/daemon-session";
`, {
  "@getpaseo/plugin/client": `
    export class PluginFileConflictError extends Error { constructor(text = "The file changed on disk.") { super(text); } }
    export class PluginFileDeletedError extends Error { constructor(text = "The file was deleted.") { super(text); } }`,
});
const { DaemonClient } = await import(pathToFileURL(require.resolve("@getpaseo/client/internal/daemon-client")));

const session = (message) => JSON.stringify({ type: "session", message });
const CWD = "/repo";
const PATHS = ["a.txt", "b.png"];

/** What each view was told keeps its order. Nobody waits for the order between views and jobs. */
const told = (lines) => {
  const place = (line) => {
    const [, view, number] = /^(view )?(\d+)/.exec(line);
    return Number(number) + (view ? 0 : 1000);
  };
  return lines.toSorted((one, other) => place(one) - place(other));
};

async function play(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  Object.assign(clock, { steady: 0, slept: 0 });
  clock.timers.clear();

  let asked = [];
  let did = [];
  const say = (line) => did.push(line);
  const sockets = [];
  const requests = [];
  const numbers = new Map();
  const names = [];
  const features = {
    ownedSubscriptions: true, workspaceFileEditing: random() < 0.9, fileByteWrites: random() < 0.8,
  };
  /** Older daemons do not tell all of a file. */
  const [tellsKind, tellsRevision] = [random() < 0.7, random() < 0.8];

  /** What is on the disk of the daemon. */
  const disk = new Map(PATHS.map((path) => [path, random() < 0.8 ? { bytes: Buffer.from("0"), count: 0 } : null]));
  let count = 0;
  const put = (path, bytes) => disk.set(path, { bytes, count: ++count });
  const about = ({ bytes, count: number }) => ({
    // Two versions can look the same to a daemon that knows no revisions.
    modifiedAt: `2026-01-01T00:00:0${number % 3}.000Z`, size: bytes.length, ...(tellsRevision ? { revision: `r${number}` } : {}),
  });
  const kindOf = (path) => (path.endsWith("png") ? { kind: "image", mimeType: "image/png" } : { kind: "text", mimeType: "text/plain" });
  const versionOf = (path) => {
    const now = disk.get(path);
    if (random() < 0.05) return { status: "error", cwd: CWD, path, error: "EACCES" };
    if (!now) return { status: "missing", cwd: CWD, path };
    return { status: "ready", cwd: CWD, path, ...about(now), ...(tellsKind ? kindOf(path) : {}) };
  };

  const openSocket = () => {
    const number = sockets.length;
    const listeners = { open: new Set(), close: new Set(), error: new Set(), message: new Set() };
    const socket = {
      readyState: 0,
      open: true,
      emit: (event, value) => [...listeners[event]].forEach((listener) => listener(value)),
      addEventListener: (event, listener) => listeners[event].add(listener),
      removeEventListener: (event, listener) => listeners[event].delete(listener),
      close() {
        socket.open = false;
      },
      send(json) {
        const { type, message } = JSON.parse(json);
        if (type !== "session") return;
        const { requestId, ...request } = message;
        requests.push({ socket: number, id: requestId, ...request });
        const { type: name, path, content, contentEncoding, expectedModifiedAt, expectedRevision, subscriptionId } = request;
        const more = [path, content && JSON.stringify(content), contentEncoding, expectedModifiedAt, expectedRevision, subscriptionId];
        asked.push({ requestId, name, line: [name, ...more.filter(Boolean)].join(" ") });
      },
    };
    sockets.push(socket);
    return socket;
  };
  const client = new DaemonClient({
    url: "ws://daemon.example/ws", clientId: "test", clientType: "cli", webSocketFactory: openSocket,
    livenessHeartbeat: false, logger: { debug() {}, info() {}, warn() {}, error() {} },
  });

  const last = () => sockets.length - 1;
  const isOpen = () => sockets.length > 0 && sockets[last()].open;
  const greeted = () => isOpen() && sockets[last()].readyState === 1;
  const waiting = () => requests.filter((one) => !one.answered && one.socket === last());
  const speak = (type, payload) => ({ act: "say", socket: last(), text: session({ type, payload }) });
  /** Subscriptions that the daemon knows. */
  const live = () => names.filter((name) => name.socket === last() && !name.released);

  const answer = (request) => {
    request.answered = true;
    const requestId = request.id;
    if (random() < 0.06) return speak("rpc_error", { requestId, requestType: request.type, error: "not now", code: "busy" });
    const { path } = request;
    switch (request.type) {
      case "subscription.release.request":
        names.find(({ name }) => name === request.subscriptionId).released = true;
        return speak("subscription.release.response", { requestId, subscriptionId: request.subscriptionId });
      case "fs.file.subscribe.request": {
        const name = `s${names.length}`;
        names.push({ name, path, socket: last() });
        return speak("fs.file.subscribe.response", { requestId, subscriptionId: name, initial: versionOf(path) });
      }
      case "file_explorer_request": {
        const now = disk.get(path);
        const payload = { requestId, cwd: CWD, path, mode: "file", directory: null, file: null, error: null };
        if (!now) return speak("file_explorer_response", { ...payload, error: "ENOENT" });
        const whole = { path, ...about(now), ...kindOf(path), encoding: "base64", content: now.bytes.toString("base64") };
        return speak("file_explorer_response", { ...payload, file: whole });
      }
      case "fs.file.write.request": {
        const now = disk.get(path);
        const said = (result) => speak("fs.file.write.response", { requestId, result });
        if (random() < 0.05) return said({ status: "error", error: "ENOSPC" });
        const { modifiedAt, revision } = now ? about(now) : {};
        const isExpected = request.expectedRevision ? request.expectedRevision === revision : request.expectedModifiedAt === modifiedAt;
        if (!isExpected) return said({ status: "conflict", version: versionOf(path) });
        put(path, Buffer.from(request.content, request.contentEncoding ?? "utf8"));
        return said({ status: "written", ...about(disk.get(path)) });
      }
      default: throw new Error(request.type);
    }
  };
  const change = () => {
    const path = pick(PATHS);
    const kind = random();
    if (kind < 0.35) disk.set(path, null);
    else put(path, Buffer.from(`${random() < 0.3 ? "\ufeff" : ""}${count % 4}${"x".repeat(count % 3)}`));
  };

  const views = [];
  const holds = [];
  let jobs = 0;
  const report = (promise, show = () => "ok") => {
    const number = jobs++;
    promise.then((value) => say(`${number} ${show(value)}`), (error) => say(`${number} failed: ${error.message}`));
  };
  const anyView = () => Math.floor(random() * views.length);
  const ACTS = [
    [1, () => true, () => ({ act: "wait", time: pick([200, 2000, 9000]) })],
    [0.1, () => true, () => ({ act: "wait", time: 61_000 })],
    [20, () => !client.isConnected, () => ({ act: "connect" })],
    [40, () => isOpen() && sockets[last()].readyState === 0, () => ({ act: "opened", socket: last() })],
    [60, () => greeted() && !client.isConnected, () => speak("status", {
      status: "server_info", serverId: "srv_test", hostname: null, version: null, features,
    })],
    [2, () => views.length < 4, () => ({ act: "open", path: pick(PATHS) })],
    [4, () => views.length > 0, () => ({ act: "look", view: anyView(), looks: random() < 0.75 })],
    [0.4, () => views.length > 0, () => ({ act: "retry", view: anyView() })],
    [3, () => views.length > 0, () => ({ act: "read", view: anyView(), as_text: random() < 0.7 })],
    [4, () => views.length > 0, () => ({ act: "write", view: anyView(), text: `${jobs}`, as_text: random() < 0.8, force: random() < 0.4 })],
    [0.8, () => views.length > 0, () => ({ act: "hold", view: anyView() })],
    [1.6, () => holds.some((hold) => hold), () => ({ act: "resume", hold: holds.indexOf(pick(holds.filter((hold) => hold))) })],
    [0.3, () => views.length > 0, () => ({ act: "close", view: anyView() })],
    [16, () => client.isConnected && waiting().length > 0, () => answer(pick(waiting()))],
    [3, () => true, () => (change(), { act: "wait", time: 0 })],
    [6, () => client.isConnected && live().length > 0, () => {
      const { name, path } = pick(live());
      return speak("fs.file.update", { subscriptionId: name, version: versionOf(path) });
    }],
    [0.5, isOpen, () => ({ act: "closed", socket: last(), code: 1006, reason: "" })],
  ];
  const showText = (text) => JSON.stringify(text);
  const describe = (shown) => {
    if (shown.status !== "ready") return [shown.status, shown.error].filter(Boolean).join(" ");
    return ["ready", shown.kind, shown.mimeType, shown.size, shown.modifiedAt, shown.revision].filter((one) => one !== undefined).join(" ");
  };
  const perform = async (step) => {
    const socket = sockets[step.socket];
    const view = views[step.view];
    switch (step.act) {
      case "wait": return clock.advance(step.time);
      case "connect": return void client.connect().catch(() => {});
      case "open": {
        const handle = new FileHandle(createDaemonFileSession(client, features), { cwd: CWD, path: step.path }, `${CWD}/${step.path}`);
        const number = views.push(handle) - 1;
        handle.subscribe(() => say(`view ${number} ${describe(handle.getSnapshot())}`));
        handle.file.watch(({ type }) => say(`view ${number} is ${type}`));
        return;
      }
      case "look": return view.setObserving(step.looks);
      case "retry": return view.retry();
      case "read":
        if (step.as_text) return report(view.file.readText(), showText);
        return report(view.file.readBytes(), (bytes) => [...bytes].join(","));
      case "write": {
        const options = { force: step.force };
        if (step.as_text) return report(view.file.writeText(step.text, options));
        return report(view.file.writeBytes(new TextEncoder().encode(step.text), options));
      }
      case "hold": return void holds.push(view.holdWrites());
      case "resume": {
        holds[step.hold]();
        holds[step.hold] = null;
        return;
      }
      case "close": return view.dispose();
      case "opened":
        socket.readyState = 1;
        return socket.emit("open");
      case "closed":
        socket.readyState = 3;
        socket.open = false;
        return socket.emit("close", { code: step.code, reason: step.reason });
      case "say": return socket.emit("message", { data: step.text });
    }
  };

  const steps = [];
  let isKnown = false;
  for (let step = 0; step < 100; step += 1) {
    // Only a daemon that is known can say what it is able to do.
    isKnown ||= client.isConnected;
    const able = (isKnown ? ACTS : ACTS.slice(2, 5)).filter(([, makesSense]) => makesSense());
    let place = random() * able.reduce((sum, [weight]) => sum + weight, 0);
    const [, , make] = able.find(([weight]) => (place -= weight) < 0) ?? able.at(-1);
    const next = make();
    const kept = { ...next };
    if (next.act === "say") for (const [id, number] of numbers) kept.text = kept.text.replace(id, `request-${number}`);
    [asked, did] = [[], []];
    await perform(next);
    await settle();
    // The end of a subscription is asked for a moment later than the rest, and nobody waits for that.
    const isLate = ({ name }) => Number(name === "subscription.release.request");
    const inOrder = asked.toSorted((one, other) => isLate(one) - isLate(other));
    for (const { requestId } of inOrder) numbers.set(requestId, numbers.size);
    steps.push({ ...kept, asked: inOrder.map(({ line }) => line), told: told(did) });
  }
  return { seed, steps };
}

const first = Number(values.seed);
const stories = [];
for (let count = 0; count < Number(values.stories); count += 1) stories.push(await play(first * 100_000 + count));
writeFileSync(file, `${stories.map((story) => JSON.stringify(story)).join("\n")}\n`);
const steps = stories.flatMap((story) => story.steps);
console.log(`${stories.length} stories, ${steps.length} steps, ${steps.flatMap(({ told }) => told).length} lines`);
process.exit(0);
