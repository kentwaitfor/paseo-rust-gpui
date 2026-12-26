// Checks what the `paseo daemon` commands do to a daemon, on a home folder and port of their own.
import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { WebSocket } from "ws";
import { withoutProviders } from "./programs.ts";
import { sandboxed } from "./sandbox.ts";

const PASEO = path.join(import.meta.dirname, "..", "node_modules", ".bin", "paseo");
let root: string;
let home: string;

/** The `paseo daemon` command in the sandbox. The daemon that it starts stays in there too. */
const paseoDaemon = (...args: string[]) =>
  sandboxed({ command: process.execPath, args: [PASEO, "daemon", ...args, "--home", home] });

interface Outcome {
  code: number;
  stdout: string;
  stderr: string;
  /** Whatever the command printed. */
  json: any;
}

const environment = () => ({
  // Only the system's own programs and Node, so that the daemon finds no agent program to ask.
  PATH: withoutProviders(`${path.dirname(process.execPath)}:/usr/bin:/bin`),
  HOME: root,
  TMPDIR: os.tmpdir(),
  SHELL: "/bin/sh",
});

function daemon(...args: string[]): Promise<Outcome> {
  // A background start must ignore this. Port 1 would fail.
  const env = { ...environment(), PASEO_LISTEN: "127.0.0.1:1" };
  const { command, args: all } = paseoDaemon(...args, "--json");
  return new Promise((resolve) => {
    execFile(command, all, { env }, (error, stdout, stderr) => {
      const text = stdout.trim() || stderr.trim();
      const start = text.search(/^\{/m);
      let json: unknown = null;
      try {
        json = JSON.parse(text.slice(start));
      } catch {}
      resolve({ code: typeof error?.code === "number" ? error.code : 0, stdout, stderr, json });
    });
  });
}

const writeConfig = (extra: object = {}): Promise<void> =>
  // `start` ignores the environment, so without this file it would use Paseo's usual port and relay.
  writeFile(
    path.join(home, "config.json"),
    JSON.stringify({
      version: 1,
      daemon: { listen: "127.0.0.1:0", relay: { enabled: false }, ...extra },
      features: { dictation: { enabled: false }, voiceMode: { enabled: false } },
    }),
  );

async function connect(listen: string): Promise<DaemonClient> {
  const client = new DaemonClient({
    url: `ws://${listen}/ws`,
    clientId: "parity-commands",
    clientType: "cli",
    appVersion: "0.22.4",
    reconnect: { enabled: false },
    webSocketFactory: (url: string, init?: { protocols?: string[] }) =>
      new WebSocket(url, init?.protocols) as never,
  });
  await client.connect();
  return client;
}

before(async () => {
  root = await realpath(await mkdtemp(path.join(os.tmpdir(), "parity-commands-")));
  home = path.join(root, ".paseo");
  await mkdir(home, { mode: 0o700 });
  await writeConfig();
});

after(async () => {
  await daemon("stop", "--force");
  await rm(root, { recursive: true, force: true });
});

test("without a daemon", async () => {
  const [status, stop, restart, pair] = await Promise.all([
    daemon("status"),
    daemon("stop"),
    daemon("restart"),
    daemon("pair"),
  ]);
  assert.equal(status.code, 0);
  assert.equal(status.json.localDaemon, "stopped");
  assert.equal(stop.code, 0);
  assert.equal(stop.json.action, "not_running");
  assert.equal(restart.code, 1);
  assert.equal(restart.json.error.code, "DAEMON_NOT_RUNNING");
  assert.match(restart.stderr, /DAEMON_NOT_RUNNING/);
  assert.equal(pair.code, 1);
  assert.match(pair.stdout + pair.stderr, /RELAY_DISABLED/);
});

test("options that cannot be used", async () => {
  const [both, timeout] = await Promise.all([
    daemon("stop", "--force", "--keep-terminals"),
    daemon("stop", "--timeout", "soon"),
  ]);
  assert.deepEqual([both.code, both.json.error.code], [1, "INVALID_OPTIONS"]);
  assert.deepEqual([timeout.code, timeout.json.error.code], [1, "INVALID_TIMEOUT"]);
});

test("start, reload, restart and stop", async () => {
  const started = await daemon("start");
  assert.equal(started.json.action, "started", started.stderr);
  const again = await daemon("start");
  assert.deepEqual([again.json.action, again.json.pid], ["already_running", started.json.pid]);

  let client = await connect(started.json.listen);
  const project = path.join(root, "project");
  await mkdir(project);
  const workspaceId = (await client.openProject(project)).workspace?.id;
  const opened = await client.createTerminal(project, "contract", undefined, { workspaceId });
  const terminalId = opened.terminal?.id;
  assert.ok(terminalId, JSON.stringify(opened));
  const line = "env | grep -o '^PASEO_[A-Z_]*' | sort | tr '\\n' ' '; echo; echo do''ne";
  client.sendTerminalInput(terminalId, { type: "input", data: `${line}\r` });
  const screen = async (): Promise<string> => (await client.captureTerminal(terminalId)).lines.join("\n");
  for (let tries = 0; !(await screen()).includes("done") && tries < 100; tries += 1) await delay(100);
  const names = new Set((await screen()).replaceAll("\n", "").match(/PASEO_[A-Z_]+/g));
  const given = ["PASEO_TERMINAL_ID", "PASEO_ACTIVITY_TOKEN", "PASEO_TERMINAL_ACTIVITY_URL", "PASEO_WORKSPACE_ID"];
  for (const name of given) {
    assert.ok(names.has(name), `${name} in ${[...names]}`);
  }
  for (const name of ["PASEO_LISTEN", "PASEO_SUPERVISED", "PASEO_NODE_ENV"]) {
    assert.ok(!names.has(name), name);
  }
  await client.close();

  // A further address needs a port of its own.
  await writeConfig({ listen: "127.0.0.1:0,127.0.0.1:0" });
  assert.equal((await daemon("reload")).code, 1);
  await writeConfig({ appendSystemPrompt: "Be brief." });
  const reloaded = await daemon("reload");
  assert.equal(reloaded.code, 0, reloaded.stderr);
  assert.ok(reloaded.json.appliedPaths.includes("daemon.appendSystemPrompt"), reloaded.stdout);
  await writeConfig();

  const restarted = await daemon("restart");
  assert.equal(restarted.json.action, "restarted", restarted.stderr);
  assert.equal(restarted.json.supervisorPid, started.json.pid);
  assert.notEqual(restarted.json.workerPid, restarted.json.previousWorkerPid);
  const lock = JSON.parse(await readFile(path.join(home, "paseo.pid"), "utf8"));
  client = await connect(lock.listen);
  assert.match(await screen(), /done/, "the terminal is still there");
  await client.close();

  const kept = await daemon("stop", "--keep-terminals");
  assert.equal(kept.json.action, "stopped", kept.stderr);
  const next = await daemon("start");
  assert.equal(next.json.action, "started", next.stderr);
  client = await connect(next.json.listen);
  assert.match(await screen(), /done/, "the terminal outlived the whole daemon");
  await client.close();

  const stopped = await daemon("stop");
  assert.deepEqual([stopped.json.action, stopped.json.forced], ["stopped", false]);
  assert.equal((await daemon("status")).json.localDaemon, "stopped");
});

test("a fault in the config stops the start", async () => {
  await writeConfig({ relay: { enabled: false, nonsense: 1 } });
  const failed = await daemon("start");
  await writeConfig();
  assert.equal(failed.code, 1);
  assert.equal(failed.json.error.code, "DAEMON_START_FAILED");
});

test("a password cannot be set without a terminal to type it in", async () => {
  const refused = await daemon("set-password");
  assert.equal(refused.code, 1);
  assert.equal(refused.json.error.code, "PASSWORD_TTY_REQUIRED", refused.stderr);
});

test("run stays in the foreground and takes settings from the environment", async () => {
  // The config has no password, so a refusal shows that the one from the environment counts.
  const env = { ...environment(), PASEO_PASSWORD: "parity-password" };
  const { command, args } = paseoDaemon("run");
  const running = spawn(command, args, { env, stdio: "ignore" });
  const ended = once(running, "exit");
  try {
    let status = await daemon("status");
    for (let tries = 0; status.json.localDaemon !== "running" && tries < 60; tries += 1) {
      await delay(250);
      status = await daemon("status");
    }
    assert.equal(status.json.localDaemon, "running", status.stdout);
    const { listen } = JSON.parse(await readFile(path.join(home, "paseo.pid"), "utf8"));
    assert.equal((await fetch(`http://${listen}/api/status`)).status, 401);
    const headers = { authorization: "Bearer parity-password" };
    const answer = await fetch(`http://${listen}/api/status`, { headers });
    assert.equal(((await answer.json()) as { passwordManagedByEnv: boolean }).passwordManagedByEnv, true);
    const removed = await daemon("set-password", "--remove");
    assert.deepEqual([removed.code, removed.json.error.code], [1, "PASSWORD_MANAGED_BY_ENV"]);
    assert.equal(running.exitCode, null);
  } finally {
    running.kill("SIGTERM");
  }
  const [code] = await ended;
  assert.equal(code, 0);
  assert.equal((await daemon("status")).json.localDaemon, "stopped");
});
