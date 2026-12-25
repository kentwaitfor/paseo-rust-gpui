// This is our own test. It compares the port with Paseo 0.22.4.
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { startTestDaemon, type TestDaemonContext } from "../../support/cli-daemon.js";
import { DaemonClient } from "../../support/daemon-client.js";
import { ownerRequest } from "../../support/owner-request.js";

const PASSWORD = "made-up-password";
const WARNING = "Failed to start local owner IPC listener; continuing without local owner IPC";

let folder: string;
let daemon: TestDaemonContext | undefined;

beforeEach(async () => {
  // The system's own temporary folder has too long a name for a socket on a Mac.
  folder = await realpath(await mkdtemp("/tmp/paseo-listen-"));
});

afterEach(async () => {
  await daemon?.stop();
  daemon = undefined;
  await rm(folder, { recursive: true, force: true });
});

async function start(env: Record<string, string>): Promise<TestDaemonContext> {
  daemon = await startTestDaemon({ env: { XDG_RUNTIME_DIR: path.join(folder, "run"), ...env } });
  return daemon;
}

async function published({ paseoHome }: TestDaemonContext): Promise<{ listen?: string; ownerEndpoint?: string }> {
  return JSON.parse(await readFile(path.join(paseoHome, "paseo.pid"), "utf8"));
}

function clientAt(socketPath: string, password?: string): DaemonClient {
  return new DaemonClient({ url: "ws://localhost/ws", socketPath, password, reconnect: { enabled: false } });
}

async function status(socketPath: string): Promise<number> {
  return (await fetch("http://localhost/api/status", ownerRequest(socketPath))).status;
}

test.each(["", "unix://"])("a socket after %j takes connections, and they need the password", async (scheme) => {
  const socket = path.join(folder, "daemon.sock");
  const running = await start({ PASEO_LISTEN: `${scheme}${socket}`, PASEO_PASSWORD: PASSWORD });

  const lock = await published(running);
  expect(lock.listen).toBe(socket);
  expect(lock.ownerEndpoint).toBeTruthy();
  expect(lock.ownerEndpoint).not.toBe(socket);
  expect(await status(socket)).toBe(401);
  expect(await status(lock.ownerEndpoint!)).toBe(200);

  await expect(clientAt(socket, "wrong").connect()).rejects.toThrow();
  const client = clientAt(socket, PASSWORD);
  await client.connect();
  expect(client.getLastServerInfoMessage()?.localCredentialAuth).not.toBe(true);
  await client.close();

  await running.stop();
  daemon = undefined;
  expect(existsSync(socket)).toBe(false);
});

test("the daemon can listen at the user's own socket alone, and nobody needs a password there", async () => {
  const paseoHome = path.join(folder, "home");
  const workDir = path.join(folder, "work");
  await Promise.all([paseoHome, workDir].map((one) => mkdir(one)));
  const hash = createHash("sha256").update(paseoHome).digest("hex").slice(0, 16);
  const socket = path.join(folder, "run", "paseo", `owner-${hash}.sock`);
  daemon = await startTestDaemon({
    paseoHome,
    workDir,
    env: { XDG_RUNTIME_DIR: path.join(folder, "run"), PASEO_LISTEN: socket, PASEO_PASSWORD: PASSWORD },
  });

  const lock = await published(daemon);
  expect(lock.listen).toBe(socket);
  expect(lock.ownerEndpoint).toBe(socket);
  expect(await status(socket)).toBe(200);
  const client = clientAt(socket);
  await client.connect();
  expect(client.getLastServerInfoMessage()?.localCredentialAuth).toBe(true);
  await client.close();
});

test("without the user's own socket the daemon warns and goes on", async () => {
  await mkdir(path.join(folder, "run"));
  await writeFile(path.join(folder, "run", "paseo"), "in the way");
  const running = await start({});

  expect((await fetch(`http://127.0.0.1:${running.port}/api/status`)).status).toBe(200);
  expect(await published(running)).not.toHaveProperty("ownerEndpoint");
  expect(await readFile(path.join(running.paseoHome, "daemon.log"), "utf8")).toContain(WARNING);
});
