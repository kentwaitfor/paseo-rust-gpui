// Writes down which way to a host the original app takes while random ways come, go, fail and change
// their speed, for the tests of paseo-hosts. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-ways.mjs <clone> [--stories 300] [--seed 1] > ../paseo-hosts/tests/original-ways.jsonl
//
// The file with the controller needs the whole app, so only the controller itself is taken from it.

import { readFileSync } from "node:fs";
import { createRequire, registerHooks, stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parity = createRequire(new URL("../../parity/package.json", import.meta.url));
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@/")) return { url: pathToFileURL(path.join(app, `${name.slice(2)}.ts`)).href, shortCircuit: true };
    return next(name, context);
  },
});

const text = readFileSync(path.join(app, "runtime/host-runtime.ts"), "utf8");
const from = text.indexOf("const PROBE_TICK_MS");
const to = text.indexOf("\n}\n", text.indexOf("export class HostRuntimeController")) + 3;
const own = text.slice(text.indexOf("function toErrorMessage"), text.indexOf("\n}\n", text.indexOf("function toErrorMessage")) + 3);
const settled = text.slice(text.indexOf("function setSnapshotPatchField"), text.indexOf("export function isHostRuntimeConnected"));
const code = stripTypeScriptTypes(`${settled}\n${own}\n${text.slice(from, to)}`.replaceAll(/^export /gm, ""));
const choice = await import(pathToFileURL(path.join(app, "utils/connection-selection.ts")).href);
const equal = createRequire(parity.resolve("@getpaseo/server"))("node:util").isDeepStrictEqual;
const refusalOf = (error) => error?.helloRejection ?? null;
const HostRuntimeController = new Function(
  "given",
  `const { ${Object.keys(choice).join(", ")}, equal, watchdog, hashForLog, getConnectionHelloRejection, createHelloRejectedError, normalizeHelloRejection, isPlaceholderServerId, performance } = given;\n${code}\nreturn HostRuntimeController;`,
)({
  ...choice,
  equal,
  watchdog: null,
  hashForLog: () => "",
  getConnectionHelloRejection: refusalOf,
  createHelloRejectedError: (helloRejection) => Object.assign(new Error("refused"), { helloRejection }),
  normalizeHelloRejection: (rejection) => rejection,
  isPlaceholderServerId: () => false,
  performance: { now: () => now },
});

let now = 0;
const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];

const WAYS = [
  { id: "direct:box:1", type: "directTcp", endpoint: "box:1", useTls: false },
  { id: "direct:box:2", type: "directTcp", endpoint: "box:2", useTls: false },
  { id: "direct:box:3", type: "directTcp", endpoint: "box:3", useTls: false },
  { id: "socket:/one", type: "directSocket", path: "/one" },
  { id: "socket:/two", type: "directSocket", path: "/two" },
];
const speed = () => pick([1, 5, 10, 20, 45, 60, 80, 100, 130, 200, 300, 700]);
/** How it goes at the other end: a latency, or why there is none. */
const manner = () => (chance(0.72) ? speed() : pick(["down", "down", "refused"]));

function failure(how) {
  return Object.assign(new Error(how), how === "refused" ? { helloRejection: { reason: "password_required", accepts: ["password"] } } : {});
}

/** A client on one way. */
class Client {
  constructor(way, manners) {
    Object.assign(this, { way, manners, state: { status: "idle" }, trip: null, heard: null, helloRejection: null, authFailureReason: null, lastError: null });
  }
  setReconnectEnabled() {}
  getConnectionState() {
    return this.state;
  }
  getLastLivenessRttMs() {
    return this.trip;
  }
  become(status) {
    this.state = { status };
    this.heard?.(this.state);
  }
  async connect() {
    const how = this.manners.get(this.way);
    if (typeof how === "string") throw failure(how);
    this.become("connected");
  }
  async measureLatency() {
    const how = this.manners.get(this.way);
    if (typeof how === "string") throw failure(how);
    return how;
  }
  subscribeConnectionStatus(heard) {
    this.heard = heard;
    heard(this.state);
    return () => (this.heard = null);
  }
  async close() {
    this.heard = null;
    this.state = { status: "disposed" };
  }
}

for (let count = Number(values.stories); count > 0; count--) {
  now = 0;
  const manners = new Map(WAYS.map(({ id }) => [id, manner()]));
  let made;
  const choose = () => {
    const connections = WAYS.filter(() => chance(0.55));
    if (!connections.length) connections.push(pick(WAYS));
    connections.sort(() => (chance(0.5) ? 1 : -1));
    return { serverId: "one", label: "one", connections, preferredConnectionId: pick(connections).id, password: "a" };
  };
  let host = choose();
  let asked = [];
  const controller = new HostRuntimeController({
    host,
    deps: {
      createClient: ({ connection }) => (made = new Client(connection.id, manners)),
      connectToDaemon: ({ connection }) =>
        new Promise((resolve, reject) => {
          const go = () => {
            const how = manners.get(connection.id);
            if (typeof how === "string") return reject(failure(how));
            const client = new Client(connection.id, manners);
            client.state = { status: "connected" };
            resolve({ client, serverId: "one", hostname: null });
          };
          asked.push({ way: connection.id, go });
        }),
      getClientId: async () => "client",
    },
  });
  const active = () => controller.getSnapshot().activeConnectionId;
  const client = () => controller.getClient();
  /** All that was begun is answered one after the other, in any order. */
  const answer = async () => {
    const rounds = [];
    await settle();
    while (asked.length) {
      const tried = asked.map(({ way }) => way);
      const waiting = asked;
      asked = [];
      const answers = [];
      while (waiting.length) {
        const [{ way, go }] = waiting.splice(Math.floor(random() * waiting.length), 1);
        const how = manners.get(way);
        go();
        for (let turn = 0; turn < 4; turn++) await settle();
        answers.push({ way, how, active: controller.getClient() ? active() : null });
      }
      rounds.push({ tried, answers });
    }
    return rounds;
  };
  const look = () => ({
    active: client() ? active() : null,
    probes: Object.fromEntries([...controller.getSnapshot().probeByConnectionId].filter(([id]) => host.connections.some((way) => way.id === id)).map(([id, probe]) => [id, probe.latencyMs ?? probe.status])),
  });
  const shown = (host) => ({ ways: host.connections.map(({ id }) => id), preferred: host.preferredConnectionId });
  const story = { host: shown(host), steps: [] };
  const step = async (does) => {
    const rounds = await answer();
    story.steps.push({ at: now, ...does, manners: Object.fromEntries(manners), rounds, then: look() });
  };
  void controller.start({ autoProbe: false });
  await step({ does: "start", trip: null });
  for (let left = 6 + Math.floor(random() * 24); left > 0; left--) {
    now += pick([2000, 2000, 2000, 5000, 10000, 30000, 120000, 120000, 240000, 480000]);
    if (chance(0.3)) for (const { id } of WAYS) if (chance(0.5)) manners.set(id, manner());
    const using = client();
    if (using && chance(0.8)) using.trip = pick([null, 3, 30, 60, 90, 150, 200, 400, 800]);
    const what = random();
    let trip = using?.trip ?? null;
    if (what < 0.1 && using) {
      const status = using.state.status === "connected" ? "connecting" : "connected";
      if (status === "connecting") using.trip = trip = null;
      using.become(status);
      await step({ does: status === "connected" ? "back" : "lost", trip });
    } else if (what < 0.13 && using) {
      using.helloRejection = { reason: "password_required", accepts: ["password"] };
      using.become("disconnected");
      await step({ does: "refused", trip });
    } else if (what < 0.2) {
      host = chance(0.7) ? choose() : { ...host, preferredConnectionId: pick(host.connections).id };
      void controller.updateHost(host);
      await step({ does: "change", host: shown(host), trip });
    } else {
      void controller.runProbeCycleNow();
      await step({ does: "look", trip });
    }
  }
  await controller.stop();
  console.log(JSON.stringify(story));
}
