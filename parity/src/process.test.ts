// Checks docs/process-contract.md against the original daemon, in a home folder and on a port of its own.
import assert from "node:assert/strict";
import { type ChildProcess, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { existsSync, statSync } from "node:fs";
import { mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import { request } from "node:http";
import os from "node:os";
import path from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { WebSocket } from "ws";
import { originalDaemon } from "./daemon.ts";
import { withoutProviders } from "./programs.ts";
import { sandboxed } from "./sandbox.ts";

const PASSWORD = "parity-password";
const program = sandboxed(originalDaemon());
let home: string;
let port: number;
let daemon: ChildProcess;

interface Lock {
  pid: number;
  startedAt: string;
  listen: string | null;
  serverId?: string | null;
  ownerEndpoint?: string;
  heartbeat?: true;
}

function start(extra: Record<string, string> = {}): ChildProcess {
  return spawn(program.command, program.args, {
    cwd: program.cwd,
    detached: true,
    stdio: ["ignore", "ignore", "pipe"],
    env: {
      PATH: withoutProviders(process.env.PATH ?? ""),
      HOME: home,
      TMPDIR: os.tmpdir(),
      SHELL: "/bin/sh",
      PASEO_HOME: path.join(home, ".paseo"),
      // Port 0 lets the system choose, so this can never meet the Paseo in use on this machine.
      PASEO_LISTEN: "127.0.0.1:0",
      PASEO_PASSWORD: PASSWORD,
      PASEO_RELAY_ENABLED: "0",
      PASEO_DICTATION_ENABLED: "0",
      PASEO_VOICE_MODE_ENABLED: "0",
      ...extra,
    },
  });
}

async function readLock(): Promise<Lock | null> {
  try {
    return JSON.parse(await readFile(path.join(home, ".paseo", "paseo.pid"), "utf8")) as Lock;
  } catch {
    return null;
  }
}

async function until<T>(what: string, check: () => Promise<T | null | undefined | false>): Promise<T> {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    const found = await check();
    if (found) return found;
    await delay(50);
  }
  throw new Error(`Gave up waiting: ${what}`);
}

const readyLock = () =>
  until("the daemon is ready", async () => {
    const lock = await readLock();
    return lock?.listen ? lock : null;
  });

/** The worker's process number, from its parent. */
async function workerOf(supervisor: number): Promise<number | null> {
  const ps = spawn("ps", ["-axo", "pid=,ppid="]);
  let listing = "";
  ps.stdout.on("data", (chunk) => (listing += chunk));
  await once(ps, "close");
  for (const line of listing.split("\n")) {
    const [pid, parent] = line.trim().split(/\s+/).map(Number);
    if (parent === supervisor) return pid ?? null;
  }
  return null;
}

const runs = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

interface Answer {
  status: number;
  headers: Record<string, string | string[] | undefined>;
  body: string;
}

/** node:http, because fetch does not let a caller set Host. */
async function ask(
  route: string,
  { headers = {}, method = "GET", socketPath }: { headers?: Record<string, string>; method?: string; socketPath?: string } = {},
): Promise<Answer> {
  const target = socketPath ? { socketPath } : { host: "127.0.0.1", port };
  const call = request({ ...target, path: route, method, headers, agent: false });
  call.end();
  const [response] = (await once(call, "response")) as [import("node:http").IncomingMessage];
  let body = "";
  for await (const chunk of response) body += chunk;
  return { status: response.statusCode ?? 0, headers: response.headers, body };
}

const password = { authorization: `Bearer ${PASSWORD}` };

before(async () => {
  home = await realpath(await mkdtemp(path.join(os.tmpdir(), "parity-process-")));
  daemon = start();
  daemon.stderr?.resume();
  port = Number((await readyLock()).listen?.split(":").at(-1));
});

after(async () => {
  if (daemon.pid && daemon.exitCode === null && daemon.signalCode === null) {
    daemon.kill("SIGTERM");
    await Promise.race([once(daemon, "exit"), delay(12_000, undefined, { ref: false })]);
    if (daemon.exitCode === null && daemon.signalCode === null) daemon.kill("SIGKILL");
  }
  await rm(home, { recursive: true, force: true });
});

test("the lock file names the supervisor and says where the daemon listens", async () => {
  const lock = await readyLock();
  assert.equal(lock.pid, daemon.pid);
  assert.equal(lock.heartbeat, true);
  assert.match(lock.listen ?? "", /^127\.0\.0\.1:\d+$/);
  const id = (await readFile(path.join(home, ".paseo", "server-id"), "utf8")).trim();
  assert.match(id, /^srv_[\w-]{12}$/);
  assert.equal(lock.serverId, id);
});

test("the owner socket is private and at its fixed place", async () => {
  const { ownerEndpoint = "" } = await readyLock();
  const socket = ownerEndpoint.replace(/^unix:\/\//, "");
  const hash = createHash("sha256").update(path.join(home, ".paseo")).digest("hex").slice(0, 16);
  assert.equal(path.basename(socket), `owner-${hash}.sock`);
  assert.equal(statSync(socket).mode & 0o777, 0o600);
  assert.equal(statSync(path.dirname(socket)).mode & 0o777, 0o700);
  assert.equal(statSync(path.join(home, ".paseo")).mode & 0o777, 0o700);
  assert.equal((await ask("/api/status", { socketPath: socket })).status, 200);
});

test("only the health and download routes answer without the password", async () => {
  assert.equal((await ask("/api/health")).status, 200);
  assert.equal((await ask("/api/files/download")).status, 400);
  assert.equal((await ask("/api/files/download?token=wrong")).status, 403);
  assert.equal((await ask("/api/status")).status, 401);
  assert.equal((await ask("/api/status", { headers: { authorization: "Bearer wrong" } })).status, 401);
  const status = JSON.parse((await ask("/api/status", { headers: password })).body);
  assert.equal(status.status, "server_info");
  assert.equal(status.version, "0.22.4");
  assert.equal(status.passwordConfigured, true);
  assert.equal(status.passwordManagedByEnv, true);
});

test("a foreign host name is refused before anything else", async () => {
  const refused = await ask("/api/health", { headers: { host: "example.com" } });
  assert.equal(refused.status, 403);
  assert.deepEqual(JSON.parse(refused.body), { error: "Invalid Host header" });
  for (const host of ["localhost", "x.localhost", "192.168.1.5:1"]) {
    assert.equal((await ask("/api/health", { headers: { host } })).status, 200, host);
  }
});

test("only allowed origins get CORS headers", async () => {
  const allowed = async (origin: string) =>
    (await ask("/api/health", { headers: { origin } })).headers["access-control-allow-origin"];
  assert.equal(await allowed("paseo://app"), "paseo://app");
  assert.equal(await allowed(`http://localhost:${port}`), `http://localhost:${port}`);
  assert.equal(await allowed("https://example.com"), undefined);
  assert.equal((await ask("/api/status", { method: "OPTIONS" })).status, 204);
});

test("the WebSocket checks origin and password", async () => {
  const connect = (protocols: string[], headers: Record<string, string> = {}) =>
    new WebSocket(`ws://127.0.0.1:${port}/ws`, protocols, { headers });
  const [wrong] = await once(connect(["paseo.bearer.wrong"]), "close");
  assert.equal(wrong, 4401);
  const foreign = connect([], { origin: "https://example.com" });
  const [error] = await once(foreign, "error");
  assert.match(String(error), /403/);
  const good = connect([], password);
  await once(good, "open");
  good.terminate();
});

test("a second daemon on the same folder gives up", async () => {
  const second = start();
  let errors = "";
  second.stderr?.on("data", (chunk) => (errors += chunk));
  const [code] = await once(second, "close");
  assert.equal(code, 1);
  assert.match(errors, /Another Paseo daemon is already running \(PID \d+, started /);
});

// The next test replaces the worker, which ends the waiting that this one causes.
test("too many passwords at once are turned away", async () => {
  // Two are checked at a time and 16 wait. How many of 40 are refused depends on how fast they arrive.
  const headers = { authorization: "Bearer wrong" };
  const seen = new Set<number>();
  const calls = Array.from({ length: 40 }, () => {
    const call = request({ host: "127.0.0.1", port, path: "/api/status", headers, agent: false });
    call.on("error", () => {});
    call.on("response", (response) => seen.add(response.statusCode ?? 0));
    call.end();
    return call;
  });
  await until("a refusal", async () => seen.has(429));

  const codes = new Set<number>();
  const sockets = Array.from({ length: 20 }, () => {
    const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`, ["paseo.bearer.wrong"]);
    socket.on("error", () => {});
    socket.on("close", (code) => codes.add(code));
    return socket;
  });
  await until("a refused socket", async () => codes.has(1013));
  for (const call of calls) call.destroy();
  for (const socket of sockets) socket.terminate();
});

test("a crashed worker is replaced, and the lock file shows the gap", async () => {
  const supervisor = daemon.pid ?? 0;
  const old = await until("the worker", () => workerOf(supervisor));
  process.kill(old, "SIGKILL");
  await until("listen is cleared", async () => (await readLock())?.listen === null);
  const lock = await readyLock();
  port = Number(lock.listen?.split(":").at(-1));
  assert.equal(lock.pid, supervisor);
  assert.notEqual(await workerOf(supervisor), old);
  assert.equal((await ask("/api/health")).status, 200);
});

test("the worker ends when its supervisor is killed", async () => {
  const supervisor = daemon.pid ?? 0;
  const worker = await until("the worker", () => workerOf(supervisor));
  daemon.kill("SIGKILL");
  await until("the worker ends", async () => !runs(worker));
});

test("a new daemon takes over the dead one's lock, and SIGTERM cleans up", async () => {
  daemon = start();
  daemon.stderr?.resume();
  const lock = await until("the new daemon is ready", async () => {
    const found = await readLock();
    return found?.pid === daemon.pid && found?.listen ? found : null;
  });
  const worker = await until("the worker", () => workerOf(lock.pid));
  daemon.kill("SIGTERM");
  const [code] = await once(daemon, "exit");
  assert.equal(code, 0);
  assert.equal(runs(worker), false);
  assert.equal(existsSync(path.join(home, ".paseo", "paseo.pid")), false);
});

test("a password of only spaces stops the start", async () => {
  const refused = start({ PASEO_PASSWORD: "   " });
  refused.stderr?.resume();
  const [code] = await once(refused, "close");
  assert.equal(code, 1);
});
