// This is our own test. It compares the port with Paseo 0.22.4.
import { mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { request, type RequestOptions } from "node:http";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { startTestDaemon, type TestDaemonContext } from "../../support/cli-daemon.js";
import { readOwnerEndpointFromHome } from "../../support/owner-request.js";

let folder: string;
let daemon: TestDaemonContext | undefined;

beforeEach(async () => {
  // The system's own temporary folder has too long a name for a socket on a Mac.
  folder = await realpath(await mkdtemp("/tmp/paseo-hosts-"));
});

afterEach(async () => {
  await daemon?.stop();
  daemon = undefined;
  await rm(folder, { recursive: true, force: true });
});

async function start(settings: object, env: Record<string, string> = {}): Promise<TestDaemonContext> {
  const [paseoHome, workDir] = await Promise.all(["home-", "work-"].map((name) => mkdtemp(path.join(folder, name))));
  await writeFile(path.join(paseoHome!, "config.json"), JSON.stringify({ version: 1, daemon: settings }));
  daemon = await startTestDaemon({
    paseoHome: paseoHome!,
    workDir: workDir!,
    env: { XDG_RUNTIME_DIR: path.join(folder, "run"), ...env },
  });
  return daemon;
}

/** With node:http, because fetch does not let a caller choose the name. */
function ask(target: RequestOptions, host: string, headers = {}): Promise<{ status?: number; body: string }> {
  return new Promise((resolve, reject) => {
    const asked = request({ path: "/api/health", ...target, headers: { host, ...headers }, agent: false });
    asked.on("error", reject);
    asked.on("upgrade", (answer, socket) => {
      socket.destroy();
      resolve({ status: answer.statusCode, body: "" });
    });
    asked.on("response", async (answer) => {
      let body = "";
      for await (const piece of answer) body += piece;
      resolve({ status: answer.statusCode, body });
    });
    asked.end();
  });
}

/** What a new connection to `/ws` gets. 101 means that it is open. */
function connect(target: RequestOptions, host: string, headers = {}) {
  const upgrade = {
    connection: "Upgrade",
    upgrade: "websocket",
    "sec-websocket-version": "13",
    "sec-websocket-key": "AAAAAAAAAAAAAAAAAAAAAA==",
  };
  return ask({ ...target, path: "/ws" }, host, { ...upgrade, ...headers });
}

const REFUSED = { status: 403, body: JSON.stringify({ error: "Invalid Host header" }) };

test("the file and a variable add names, and other names are refused", async () => {
  const { port, paseoHome } = await start({ hostnames: ["Mine", ".example.com"] }, { PASEO_HOSTNAMES: "other, .local" });
  const here = { host: "127.0.0.1", port };
  for (const host of ["localhost", "a.localhost:1", "[::1]", "10.0.0.1", "mine:1", "OTHER", "example.com", "a.b.local"]) {
    expect((await ask(here, host)).status, host).toBe(200);
    expect((await connect(here, host)).status, host).toBe(101);
  }
  for (const host of ["elsewhere.test", "a.mine", "notexample.com", "::1"]) {
    expect(await ask(here, host), host).toEqual(REFUSED);
    // The name counts first, also for a page that would be refused.
    const refused = await connect(here, host, { origin: "https://elsewhere.test" });
    expect(refused.status, host).toBe(403);
    expect(refused.body, host).toContain("Host not allowed");
  }
  expect((await connect(here, "mine", { origin: "https://elsewhere.test" })).body).toContain("Origin not allowed");
  expect(await readFile(path.join(paseoHome, "daemon.log"), "utf8")).toContain("Rejected connection from disallowed host");
});

test("every name can be allowed, also with the older words for it", async () => {
  const { port } = await start({ allowedHosts: ["mine"] }, { PASEO_ALLOWED_HOSTS: "True" });
  expect((await ask({ host: "127.0.0.1", port }, "elsewhere.test")).status).toBe(200);
  expect(await ask({ host: "127.0.0.1", port }, " ")).toEqual(REFUSED);
});

test("the newer words win over the older ones", async () => {
  const { port } = await start(
    { hostnames: ["newer"], allowedHosts: true },
    { PASEO_HOSTNAMES: "", PASEO_ALLOWED_HOSTS: "older" },
  );
  const here = { host: "127.0.0.1", port };
  expect((await ask(here, "newer")).status).toBe(200);
  expect((await ask(here, "older")).status).toBe(403);
});

test("on a socket the name counts only for connections that stay open", async () => {
  const socketPath = path.join(folder, "daemon.sock");
  const { paseoHome } = await start({ hostnames: ["mine"] }, { PASEO_LISTEN: socketPath });
  for (const at of [socketPath, await readOwnerEndpointFromHome(paseoHome)]) {
    expect((await ask({ socketPath: at }, "elsewhere.test")).status).toBe(200);
    expect((await connect({ socketPath: at }, "elsewhere.test")).status).toBe(403);
    expect((await connect({ socketPath: at }, "mine")).status).toBe(101);
  }
});
