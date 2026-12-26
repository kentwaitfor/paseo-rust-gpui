// The port's own test of `paseo reload`, after what bootstrap.smoke.test.ts and daemon-config-store.test.ts of Paseo
// 0.22.4 check in the program. Both daemons have to pass it.
import { mkdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { request } from "node:http";
import path from "node:path";
import { hashSync } from "bcryptjs";
import { afterEach, beforeEach, expect, test } from "vitest";
import { owner } from "../../support/agent-tools.ts";
import { runPaseoCli } from "../../support/cli.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";
import { readOwnerEndpointFromHome } from "../../support/owner-request.ts";

const BEFORE = {
  version: 1,
  daemon: {
    relay: { enabled: false, endpoint: "127.0.0.1:9", publicEndpoint: "127.0.0.1:9", useTls: false },
    git: { maxProcessesPerSecond: 64, maxProcessConcurrency: 8 },
  },
  app: { baseUrl: "https://before.example.test" },
};

let daemon: TestDaemon;
let client: DaemonClient;

beforeEach(async () => {
  daemon = await TestDaemon.start({ config: BEFORE, env: { PASEO_RELAY_ENABLED: "" } });
  client = new DaemonClient({ url: daemon.url });
  await client.connect();
});

afterEach(async () => {
  await client.close();
  await daemon.close();
});

const file = () => path.join(daemon.paseoHome, "config.json");
const edit = (config: object) => writeFile(file(), JSON.stringify(config));
const nothing = { appliedPaths: [], restartRequiredPaths: [], overrideControlledPaths: [] };
const codex = () => client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "auto" });

test("the daemon follows an edited file at once, and tells the other clients", async () => {
  expect(await client.reloadDaemonConfig("first")).toEqual({ requestId: "first", ...nothing });
  await (await owner(daemon)).list();
  await codex();
  const other = new DaemonClient({ url: daemon.url });
  await other.connect();
  const told: string[] = [];
  other.on("status", (message) => told.push(JSON.stringify(message)));
  await other.observeEvents(["status.daemon_config_changed"]).ready;

  await edit({
    ...BEFORE,
    daemon: {
      relay: { ...BEFORE.daemon.relay, enabled: true },
      git: { maxProcessesPerSecond: 5, maxProcessConcurrency: 1 },
      mcp: { enabled: false },
      appendSystemPrompt: "Be brief.",
    },
    app: { baseUrl: "https://after.example.test" },
    agents: { idleRuntimeCleanup: false, catalogRefreshTimeoutMs: 5000, providers: { codex: { enabled: false } } },
  });
  expect(await client.reloadDaemonConfig()).toMatchObject({
    appliedPaths: [
      "agents.catalogRefreshTimeoutMs",
      "agents.idleRuntimeCleanup",
      "agents.providers",
      "app.baseUrl",
      "daemon.appendSystemPrompt",
      "daemon.git.maxProcessConcurrency",
      "daemon.git.maxProcessesPerSecond",
      "daemon.mcp.enabled",
      "daemon.relay.enabled",
    ],
    restartRequiredPaths: [],
    overrideControlledPaths: [],
  });

  await expect.poll(() => told.join()).toMatch(/daemon_config_changed.*after\.example\.test/);
  const { config } = await client.getDaemonConfig();
  expect(config).toMatchObject({
    app: { baseUrl: "https://after.example.test" },
    git: { maxProcessesPerSecond: 5, maxProcessConcurrency: 1 },
    idleRuntimeCleanup: false,
    appendSystemPrompt: "Be brief.",
    relay: { enabled: true },
    mcp: { enabled: false, injectIntoAgents: false },
    catalogRefreshTimeoutMs: 5000,
  });
  expect((await client.getDaemonStatus()).relay).toMatchObject({ enabled: true });
  expect((await client.getDaemonPairingOffer()).url).toContain("https://after.example.test/#offer=");
  await expect(codex()).rejects.toThrow(/disabled/i);
  const refused = await (await owner(daemon)).ask("tools/list");
  expect(refused.status).toBe(404);
  await other.close();

  await edit(BEFORE);
  expect((await client.reloadDaemonConfig()).appliedPaths).toHaveLength(9);
  await codex();
}, 60_000);

test("the daemon follows at once who may reach it by which name, and from which page", async () => {
  // With node:http, because fetch does not let a caller choose the name.
  const ask = (headers: Record<string, string>) =>
    new Promise<{ status?: number; origin?: string }>((resolve, reject) => {
      const asked = request({ port: daemon.port, host: "127.0.0.1", path: "/api/health", headers, agent: false });
      asked.on("error", reject);
      asked.on("response", (answer) => {
        answer.resume();
        resolve({ status: answer.statusCode, origin: answer.headers["access-control-allow-origin"] });
      });
      asked.end();
    });
  const origin = "https://page.example.test";
  expect((await ask({ host: "mine.example.test" })).status).toBe(403);
  expect((await ask({ origin })).origin).toBeUndefined();

  const access = { hostnames: [".example.test"], cors: { allowedOrigins: [origin] }, trustedProxies: ["10.0.0.0/8"] };
  await edit({ ...BEFORE, daemon: { ...BEFORE.daemon, ...access } });
  expect(await client.reloadDaemonConfig()).toMatchObject({
    ...nothing,
    appliedPaths: ["daemon.cors.allowedOrigins", "daemon.hostnames", "daemon.trustedProxies"],
  });
  expect((await ask({ host: "mine.example.test" })).status).toBe(200);
  expect((await ask({ origin })).origin).toBe(origin);
  expect((await client.getDaemonConfig()).config).toMatchObject(access);

  // The older word for the names is no other setting.
  const { hostnames: allowedHosts, ...rest } = access;
  await edit({ ...BEFORE, daemon: { ...BEFORE.daemon, ...rest, allowedHosts } });
  expect(await client.reloadDaemonConfig()).toMatchObject(nothing);

  await edit(BEFORE);
  expect((await client.reloadDaemonConfig()).appliedPaths).toHaveLength(3);
  expect((await ask({ host: "mine.example.test" })).status).toBe(403);
  expect((await ask({ origin })).origin).toBeUndefined();
}, 60_000);

test("a password in the edited file counts at once, and one from the start stays", async () => {
  const password = hashSync("made-up-password", 4);
  const status = (secret?: string) =>
    fetch(`http://127.0.0.1:${daemon.port}/api/status`, {
      headers: secret ? { Authorization: `Bearer ${secret}` } : {},
    }).then((answer) => answer.status);
  const local = () => readOwnerEndpointFromHome(daemon.paseoHome);
  const own = new DaemonClient({ url: "ws://localhost/ws", socketPath: await local() });
  await own.connect();
  await edit({ ...BEFORE, daemon: { ...BEFORE.daemon, auth: { password } } });
  expect(await own.reloadDaemonConfig()).toMatchObject({ ...nothing, appliedPaths: ["daemon.auth.password"] });
  expect(await own.reloadDaemonConfig()).toMatchObject(nothing);
  expect([await status(), await status("made-up-password")]).toEqual([401, 200]);

  await edit(BEFORE);
  expect(await own.reloadDaemonConfig()).toMatchObject({ ...nothing, appliedPaths: ["daemon.auth.password"] });
  expect(await status()).toBe(200);
  await own.close();

  await client.close();
  await daemon.close();
  const env = { PASEO_RELAY_ENABLED: "", PASEO_PASSWORD: "made-up-at-start" };
  daemon = await TestDaemon.start({ config: BEFORE, env });
  client = new DaemonClient({ url: daemon.url, password: "made-up-at-start" });
  await client.connect();
  await edit({ ...BEFORE, daemon: { ...BEFORE.daemon, auth: { password } } });
  expect(await client.reloadDaemonConfig()).toMatchObject({
    ...nothing,
    overrideControlledPaths: ["daemon.auth.password"],
  });
  expect([await status("made-up-password"), await status("made-up-at-start")]).toEqual([401, 200]);
}, 60_000);

test("what needs a restart is named each time, and what the start decided once", async () => {
  await edit({
    ...BEFORE,
    daemon: { ...BEFORE.daemon, listen: "127.0.0.1:1", relay: { ...BEFORE.daemon.relay, endpoint: "127.0.0.1:8" } },
    worktrees: { root: "/elsewhere" },
  });
  const restartRequiredPaths = ["daemon.relay.endpoint", "worktrees.root"];
  expect(await client.reloadDaemonConfig()).toMatchObject({
    appliedPaths: [],
    restartRequiredPaths,
    overrideControlledPaths: ["daemon.listen"],
  });
  expect(await client.reloadDaemonConfig()).toMatchObject({ ...nothing, restartRequiredPaths });
}, 60_000);

test("a mistake in the file is refused, and the daemon goes on as before", async () => {
  await writeFile(file(), "{ nope");
  await expect(client.reloadDaemonConfig()).rejects.toThrow(/JSON/);
  await edit({ ...BEFORE, agents: { idleRuntimeCleanup: false }, daemon: { appendSystemPrompt: 1 } });
  await expect(client.reloadDaemonConfig()).rejects.toThrow();
  expect((await client.getDaemonConfig()).config).toMatchObject({ idleRuntimeCleanup: true });

  // Names that are not known are mistakes too, and all mistakes are named at once.
  await edit({
    ...BEFORE,
    deamon: {},
    daemon: { ...BEFORE.daemon, relay: { enabled: false, endpont: "a" }, git: { maxProcessConcurrency: 0 } },
    log: { level: "loud" },
  });
  const wrong = await client.reloadDaemonConfig().then(String, (error: Error) => error.message);
  expect(wrong).toContain(
    [
      `[Config] Invalid config in ${file()}:`,
      "  - daemon.git.maxProcessConcurrency: Too small: expected number to be >0",
      '  - daemon.relay: Unrecognized key: "endpont"',
      '  - log.level: Invalid option: expected one of "trace"|"debug"|"info"|"warn"|"error"|"fatal"',
      '  - : Unrecognized key: "deamon"',
    ].join("\n"),
  );
  // Nobody can change a file that is wrong.
  await expect(client.patchDaemonConfig({ idleRuntimeCleanup: false })).rejects.toThrow(/Invalid config/);
  const refused = await runPaseoCli({ daemon, args: ["reload", "--json"] });
  expect(refused.exitCode).toBe(1);
}, 60_000);

test("a client hears why the file cannot be read", async () => {
  const refusal = () => client.reloadDaemonConfig().then(String, (error: Error) => error.message);
  await rm(file());
  await mkdir(file());
  expect(await refusal()).toContain(
    `[Config] Failed to read ${file()}: EISDIR: illegal operation on a directory, read`,
  );
  await rm(file(), { recursive: true });
  await symlink("config.json", file());
  expect(await refusal()).toContain(
    `[Config] Failed to read ${file()}: ELOOP: too many symbolic links encountered, open '${file()}'`,
  );
}, 60_000);

test("a daemon does not start with a mistake in the file", async () => {
  const daemon = { ...BEFORE.daemon, listenn: "127.0.0.1:1" };
  await expect(TestDaemon.start({ config: { ...BEFORE, daemon } })).rejects.toThrow("exited at startup");
}, 60_000);

test("a client's change and an edit of the file do not hide each other", async () => {
  const saved = JSON.parse(await readFile(file(), "utf8")) as typeof BEFORE;
  await edit({ ...saved, daemon: { ...saved.daemon, browserTools: { enabled: true } } });
  await client.patchDaemonConfig({ idleRuntimeCleanup: false });
  const { exitCode, stdout } = await runPaseoCli({ daemon, args: ["reload", "--json"] });
  expect(exitCode).toBe(0);
  expect(JSON.parse(stdout)).toMatchObject({ ...nothing, appliedPaths: ["daemon.browserTools.enabled"] });
  expect((await client.getDaemonConfig()).config).toMatchObject({ idleRuntimeCleanup: false });

  await client.patchDaemonConfig({ mcp: { injectIntoAgents: false } });
  expect(await client.reloadDaemonConfig()).toMatchObject(nothing);
}, 60_000);
