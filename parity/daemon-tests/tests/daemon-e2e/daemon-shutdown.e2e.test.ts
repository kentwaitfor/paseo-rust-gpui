// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/daemon-shutdown.e2e.test.ts. Only the setup was changed:
// the whole daemon is started, not its worker, and SIGTERM asks it to stop in place of a message from its supervisor.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer, type AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { WebSocket } from "ws";
import { expect, test } from "vitest";
import { refuseRealOnes, withoutProviders } from "../../../src/programs.ts";
import { daemonUnderTest } from "../../support/daemon-program.ts";

async function withDaemon(run: (listen: string, shutdown: () => Promise<void>) => Promise<void>) {
  const home = await mkdtemp(path.join(tmpdir(), "paseo-shutdown-"));
  const port = await freePort();
  const { command, args, cwd } = daemonUnderTest();
  const env = {
    // No provider program is in these folders.
    PATH: withoutProviders("/usr/bin:/bin:/usr/sbin:/sbin"),
    HOME: home,
    PASEO_HOME: home,
    PASEO_LISTEN: `127.0.0.1:${port}`,
    PASEO_RELAY_ENABLED: "false",
    PASEO_LOCAL_SPEECH_AUTO_DOWNLOAD: "0",
  };
  refuseRealOnes(env);
  const daemon = spawn(command, args, { cwd, stdio: ["ignore", "pipe", "pipe"], env });
  let output = "";
  daemon.stdout.on("data", (chunk) => {
    output += String(chunk);
  });
  daemon.stderr.on("data", (chunk) => {
    output += String(chunk);
  });
  const closed = once(daemon, "close");
  const exited = once(daemon, "exit");

  try {
    await waitForReady();
    await run(`127.0.0.1:${port}`, shutdown);
  } finally {
    if (daemon.exitCode === null && daemon.signalCode === null) daemon.kill("SIGKILL");
    await exited;
    await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }

  async function waitForReady() {
    const deadline = Date.now() + 30_000;
    while (!(await answers(port))) {
      if (daemon.exitCode !== null) {
        throw new Error(`Daemon exited during startup (${daemon.exitCode}): ${output}`);
      }
      if (Date.now() > deadline) throw new Error("Daemon did not start");
      await delay(20);
    }
  }

  async function shutdown() {
    daemon.kill("SIGTERM");
    const [code, signal] = await withTimeout(closed, 15_000, "Daemon did not exit");
    expect({ code, signal, forced: output.includes("Forcing shutdown") }).toEqual({
      code: 0,
      signal: null,
      forced: false,
    });
  }
}

async function freePort(): Promise<number> {
  const server = createServer().listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address() as AddressInfo;
  server.close();
  await once(server, "close");
  return port;
}

/** The daemon serves HTTP before it accepts WebSockets, so only a completed upgrade counts. */
async function answers(port: number): Promise<boolean> {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`, { handshakeTimeout: 1_000 });
  try {
    await once(socket, "open");
    socket.close();
    await once(socket, "close");
    return true;
  } catch {
    return false;
  }
}

async function withTimeout<T>(promise: Promise<T>, ms: number, message: string): Promise<T> {
  const timer = new AbortController();
  const late = delay(ms, undefined, { signal: timer.signal }).then(() => {
    throw new Error(message);
  });
  try {
    return await Promise.race([promise, late]);
  } finally {
    late.catch(() => {});
    timer.abort();
  }
}

async function withPeer(listen: string, run: (socket: WebSocket) => Promise<void>) {
  const socket = new WebSocket(`ws://${listen}/ws`, { handshakeTimeout: 5_000 });
  try {
    await once(socket, "open");
    await run(socket);
  } finally {
    socket.terminate();
  }
}

async function startSession(socket: WebSocket) {
  const status = once(socket, "message");
  socket.send(
    JSON.stringify({
      type: "hello",
      clientId: "shutdown-peer",
      clientType: "browser",
      protocolVersion: 1,
    }),
  );
  const [data] = await withTimeout(status, 5_000, "Daemon did not send server info");
  expect(JSON.parse(String(data))).toMatchObject({
    type: "session",
    message: { type: "status", payload: { status: "server_info" } },
  });
}

test("the daemon exits cleanly and closes a responsive peer", async () => {
  await withDaemon((listen, shutdown) =>
    withPeer(listen, async (socket) => {
      await startSession(socket);
      const closed = once(socket, "close");
      await shutdown();
      const [code] = await withTimeout(closed, 5_000, "Peer did not close");
      expect(code).toBe(1005);
    }),
  );
}, 60_000);

test("the daemon exits cleanly with a silent session", async () => {
  await withDaemon((listen, shutdown) =>
    withPeer(listen, async (socket) => {
      await startSession(socket);
      socket.pause();
      await shutdown();
    }),
  );
}, 60_000);

test("the daemon exits cleanly with a silent peer awaiting hello", async () => {
  await withDaemon((listen, shutdown) =>
    withPeer(listen, async (socket) => {
      socket.pause();
      await shutdown();
    }),
  );
}, 60_000);
