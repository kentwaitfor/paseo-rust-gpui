// This is our own test, after "reload changes only the extra TCP listeners without replacing the main endpoint" in
// bootstrap.smoke.test.ts and listeners.test.ts of Paseo 0.22.4. Only addresses of this machine are used.
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { request } from "node:http";
import { createServer, type AddressInfo, type Server } from "node:net";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { startTestDaemon, type TestDaemonContext } from "../../support/cli-daemon.js";
import { DaemonClient } from "../../support/daemon-client.js";
import { readOwnerEndpointFromHome } from "../../support/owner-request.js";

let folder: string;
let daemon: TestDaemonContext | undefined;
const holders: Server[] = [];

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-addresses-")));
});

afterEach(async () => {
  await daemon?.stop();
  daemon = undefined;
  for (const holder of holders.splice(0)) holder.close();
  await rm(folder, { recursive: true, force: true });
});

const paseoHome = () => path.join(folder, "home");
const listenAt = (listen?: string) =>
  writeFile(
    path.join(paseoHome(), "config.json"),
    JSON.stringify({ version: 1, daemon: { listen, relay: { enabled: false } } }),
  );

async function start(listen: string, env: NodeJS.ProcessEnv = { PASEO_LISTEN: undefined }): Promise<TestDaemonContext> {
  const workDir = path.join(folder, "work");
  await Promise.all([paseoHome(), workDir].map((one) => mkdir(one)));
  await listenAt(listen);
  daemon = await startTestDaemon({ paseoHome: paseoHome(), workDir, env });
  return daemon;
}

/** Takes a free port of this machine until `free` is called. */
async function taken(): Promise<{ address: string; free: () => Promise<void> }> {
  const holder = createServer().listen(0, "127.0.0.1");
  await once(holder, "listening");
  holders.push(holder);
  const { port } = holder.address() as AddressInfo;
  return { address: `127.0.0.1:${port}`, free: () => new Promise((resolve) => holder.close(() => resolve())) };
}

async function unused(): Promise<string> {
  const { address, free } = await taken();
  await free();
  return address;
}

/** The status of an answer, or how the connection failed. Each time over a connection of its own. */
function ask(address: string, host = address): Promise<number | string | undefined> {
  const [hostname, port] = address.split(":");
  return new Promise((resolve) => {
    const asked = request({ hostname, port, path: "/api/health", headers: { host }, agent: false });
    asked.on("error", (error: NodeJS.ErrnoException) => resolve(error.code));
    asked.on("response", (answer) => {
      answer.resume();
      resolve(answer.statusCode);
    });
    asked.end();
  });
}

async function clientAt(address: string): Promise<DaemonClient> {
  const client = new DaemonClient({ url: `ws://${address}/ws`, reconnect: { enabled: false } });
  await client.connect();
  return client;
}

/** The addresses besides the main one, as `paseo daemon status` gets them. */
async function more(client: DaemonClient): Promise<Record<string, string>> {
  const { extraListeners } = await client.getDaemonStatus();
  return Object.fromEntries(extraListeners!.map(({ address, state }) => [address, state]));
}

const nothing = { appliedPaths: [], restartRequiredPaths: [], overrideControlledPaths: [] };
const applied = { ...nothing, appliedPaths: ["daemon.listen"] };

test("an edit of the other addresses counts at once, and one of the main address after a restart", async () => {
  const { port } = await start("127.0.0.1:0");
  const main = `127.0.0.1:${port}`;
  const client = await clientAt(main);
  const [first, second] = [await unused(), await unused()];
  expect(await more(client)).toEqual({});

  await listenAt(`127.0.0.1:0, ${first},${second},${first}`);
  expect(await client.reloadDaemonConfig()).toMatchObject(applied);
  expect(await client.reloadDaemonConfig()).toMatchObject(nothing);
  expect(await more(client)).toEqual({ [first]: "listening", [second]: "listening" });
  expect([await ask(first), await ask(second)]).toEqual([200, 200]);
  expect(await ask(first, "unlisted.example.test")).toBe(403);

  // Whoever is connected there has to go, and hears the answer first.
  const there = await clientAt(first);
  await listenAt(`127.0.0.1:0,${second}`);
  expect(await there.reloadDaemonConfig()).toMatchObject(applied);
  await expect.poll(() => there.getConnectionState().status, { timeout: 5_000 }).not.toBe("connected");
  expect([await ask(first), await ask(second)]).toEqual(["ECONNREFUSED", 200]);
  await there.close();

  await listenAt("127.0.0.1:1");
  const both = { ...applied, restartRequiredPaths: ["daemon.listen"] };
  expect(await client.reloadDaemonConfig()).toMatchObject(both);
  expect((await client.getDaemonStatus()).listen).toBe(main);
  expect([await ask(main), await ask(second)]).toEqual([200, "ECONNREFUSED"]);

  await listenAt(`127.0.0.1:0,${first},7000`);
  await expect(client.reloadDaemonConfig()).rejects.toThrow("Invalid extra TCP listen address: 7000");
  expect(await ask(first)).toBe("ECONNREFUSED");
  await client.close();
});

test("an address that another program has is tried again until it is free", async () => {
  const [seen, unseen] = [await taken(), await taken()];
  const { port } = await start(`127.0.0.1:0,${seen.address},${unseen.address}`);
  const lock = JSON.parse(await readFile(path.join(paseoHome(), "paseo.pid"), "utf8"));
  expect(lock.listen).toBe(`127.0.0.1:${port}`);
  const client = await clientAt(lock.listen);
  expect(await more(client)).toEqual({ [seen.address]: "waiting", [unseen.address]: "waiting" });

  await unseen.free();
  await expect.poll(() => ask(unseen.address), { timeout: 10_000 }).toBe(200);
  await seen.free();
  // The question is a reason to try again at once.
  expect(await more(client)).toEqual({ [seen.address]: "listening", [unseen.address]: "listening" });
  await client.close();
});

test("the start can name several addresses, and then the file does not count", async () => {
  const [named, other] = [await unused(), await unused()];
  await start("127.0.0.1:0", { PASEO_LISTEN: `127.0.0.1:0,${named}` });
  expect(await ask(named)).toBe(200);
  const client = await clientAt(named);
  await listenAt(`127.0.0.1:0,${other}`);
  expect(await client.reloadDaemonConfig()).toMatchObject({ ...nothing, overrideControlledPaths: ["daemon.listen"] });
  expect([await ask(named), await ask(other)]).toEqual([200, "ECONNREFUSED"]);
  await client.close();
});

test("there is no other address next to a socket", async () => {
  // The system's own temporary folder has too long a name for a socket on a Mac.
  const short = await realpath(await mkdtemp("/tmp/paseo-addresses-"));
  try {
    const socket = path.join(short, "a,b.sock");
    await start(socket, { PASEO_LISTEN: undefined, XDG_RUNTIME_DIR: path.join(short, "run") });
    const socketPath = await readOwnerEndpointFromHome(paseoHome());
    const client = new DaemonClient({ url: "ws://localhost/ws", socketPath });
    await client.connect();
    expect((await client.getDaemonStatus()).listen).toBe(socket);
    const other = await unused();
    await listenAt(`127.0.0.1:0,${other}`);
    const waits = { ...nothing, restartRequiredPaths: ["daemon.listen"] };
    expect(await client.reloadDaemonConfig()).toMatchObject(waits);
    expect(await ask(other)).toBe("ECONNREFUSED");
    await client.close();
  } finally {
    await daemon?.stop();
    daemon = undefined;
    await rm(short, { recursive: true, force: true });
  }
});
