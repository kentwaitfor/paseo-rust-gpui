// The port's own test of `paseo reload`, after what bootstrap.smoke.test.ts and daemon-config-store.test.ts of Paseo
// 0.22.4 check in the program. Both daemons have to pass it. What decides who can reach the daemon is not here: the
// port takes that over only with a restart.
import { mkdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { owner } from "../../support/agent-tools.ts";
import { runPaseoCli } from "../../support/cli.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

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
