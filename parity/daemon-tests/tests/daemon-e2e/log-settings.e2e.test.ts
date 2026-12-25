// The port's own test of the settings for the log. Both daemons have to pass it. What the worker says is not compared,
// only which lines there are, how they look and where they go.
import { existsSync } from "node:fs";
import { readdir, readFile, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, expect, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

let daemon: TestDaemon | undefined;

afterEach(async () => {
  await daemon?.close();
  daemon = undefined;
});

async function start(log?: object, env?: Record<string, string>): Promise<TestDaemon> {
  daemon = await TestDaemon.start({ config: { ...(log && { log }) }, env });
  return daemon;
}

const read = (file: string) => readFile(path.join(daemon!.paseoHome, file), "utf8");

/** Ends the daemon, and leaves its folder. */
async function stop(): Promise<void> {
  const { pid } = JSON.parse(await read("paseo.pid")) as { pid: number };
  process.kill(pid, "SIGTERM");
  await expect.poll(() => existsSync(path.join(daemon!.paseoHome, "paseo.pid")), { timeout: 15_000 }).toBe(false);
}

/** The lines that the worker wrote, without those of the supervisor and those about the end. */
async function written(file = "daemon.log"): Promise<string[]> {
  const lines = (await read(file)).split("\n").filter((line) => line !== "");
  return lines.filter((line) => !/"name":"(DaemonRunner|DaemonWorker)"/.test(line));
}

/** What the supervisor and the worker wrote about starts and ends. */
async function lifecycle(): Promise<Record<string, unknown>[]> {
  const lines = (await read("daemon.log")).split("\n");
  const own = lines.filter((line) => /"name":"(DaemonRunner|DaemonWorker)"/.test(line));
  return own.map((line) => JSON.parse(line) as Record<string, unknown>);
}

test("the log says in JSON what the worker does", async () => {
  await start();
  await expect.poll(async () => (await written()).length).toBeGreaterThan(0);
  const now = Date.now();
  for (const line of await written()) {
    const said = JSON.parse(line) as Record<string, unknown>;
    expect(Object.keys(said).slice(0, 5)).toEqual(["level", "time", "pid", "hostname", "daemonVersion"]);
    expect([10, 20, 30, 40, 50, 60]).toContain(said.level);
    expect(Math.abs(now - (said.time as number))).toBeLessThan(60_000);
    expect(said).toMatchObject({ pid: expect.any(Number), hostname: os.hostname(), msg: expect.any(String) });
  }
});

test("the log says how the daemon starts, starts again and ends", async () => {
  await start();
  const client = new DaemonClient({ url: daemon!.url });
  await client.connect();
  await client.restartServer("a test");
  const readies = async () => (await lifecycle()).filter(({ msg }) => msg === "Worker ready").length;
  await expect.poll(readies, { timeout: 15_000 }).toBe(2);
  await client.close();
  await stop();
  const lines = await lifecycle();
  for (const { time, pid } of lines) {
    expect(new Date(time as string).toISOString()).toBe(time);
    expect(pid).toBeTypeOf("number");
  }
  // Only Node has the channel that this one is about.
  const isAboutNode = ({ msg }: Record<string, unknown>) => msg === "Worker IPC channel disconnected";
  const runner = lines.filter((line) => line.name === "DaemonRunner" && !isAboutNode(line));
  expect(runner.every(({ level }) => level === "info")).toBe(true);
  const begun = [
    ["Spawning worker", { workerEntry: expect.any(String) }],
    ["Worker ready", { listen: expect.any(String) }],
  ];
  const why = { reason: "a test", keepTerminals: true };
  const end = { reason: "supervisor_received_SIGTERM", keepTerminals: false };
  const pids = { supervisorPid: expect.any(Number), workerPid: expect.any(Number) };
  const exited = ["Worker exited", { code: 0, signal: null, exit: "code 0" }];
  const said = runner.map(({ level: _, time: _time, pid: _pid, name: _name, msg, ...fields }) => [msg, fields]);
  const cleanup = said.findIndex(([msg]) => msg === "Closing terminals");
  expect(said.slice(0, cleanup)).toEqual([
    ["Starting daemon worker (IPC restart and crash restart enabled)", {}],
    ...begun,
    ["Worker requested restart", why],
    ["Restart requested", why],
    ["a test. Stopping worker for restart...", {}],
    ["Supervisor requesting graceful worker shutdown", { ...why, ...pids }],
    exited,
    ["Worker exited (code 0). Restarting worker...", {}],
    ...begun,
    ["Supervisor shutdown requested", { ...end, exitCode: 0 }],
    ["supervisor_received_SIGTERM. Stopping worker...", {}],
    ["Supervisor requesting graceful worker shutdown", { ...end, ...pids }],
    exited,
    ["Worker exited (code 0). Supervisor shutting down.", {}],
  ]);
  const when = { when: "supervisor_exit" };
  expect(said[cleanup]).toEqual(["Closing terminals", when]);
  expect(said.at(-1)).toEqual(["Terminal cleanup finished", when]);
  const [intent] = lines.filter(({ name }) => name === "DaemonWorker");
  expect(intent).toMatchObject({ level: "warn", msg: "Lifecycle intent dispatched", type: "restart", ...why });
  expect(intent).toMatchObject({ clientId: expect.any(String), requestId: expect.any(String) });
});

test("only what is important enough is written", async () => {
  await start({ level: "trace", console: { level: "error" } });
  const client = new DaemonClient({ url: daemon!.url });
  await client.connect();
  await client.close();
  expect(await written()).toEqual([]);
  // The supervisor always says what it does.
  expect(await read("daemon.log")).toContain("Spawning worker");
});

test("the variables count before the file", async () => {
  await start({ level: "error" }, { PASEO_LOG: "info" });
  await expect.poll(async () => (await written()).length).toBeGreaterThan(0);
  await daemon!.close();
  await start({ level: "info" }, { PASEO_LOG_LEVEL: "FATAL", PASEO_LOG: "info" });
  expect(await written()).toEqual([]);
});

test("the lines can be for people", async () => {
  await start({ format: "pretty" });
  await expect.poll(async () => (await written()).length).toBeGreaterThan(0);
  const [line] = await written();
  expect(() => JSON.parse(line!)).toThrow();
  expect(line).toMatch(
    /^\[\d\d:\d\d:\d\d\.\d{3}\] \u001b\[32mINFO\u001b\[39m: \u001b\[36m.+\u001b\[39m \u001b\[90m\{"daemonVersion":.+\}\u001b\[39m$/,
  );
});

test("the log can be somewhere else and has a limit", async () => {
  const file = { path: "logs/own.txt", rotate: { maxSize: "200b", maxFiles: 1 } };
  await start({ file }, { PASEO_LOG_ROTATE_SIZE: "1g", PASEO_LOG_FILE_PATH: "nowhere.log" });
  const logs = path.join(daemon!.paseoHome, "logs");
  const aside = async () => (await readdir(logs)).filter((name) => /^\d{8}-\d{4}-\d\d-own\.txt$/.test(name));
  await expect.poll(async () => (await aside()).length).toBe(1);
  await stop();
  const [full] = await aside();
  expect((await readdir(logs)).sort()).toEqual([full, "own.txt", "own.txt.txt"].sort());
  expect(await read("logs/own.txt.txt")).toBe(`${path.join(logs, full!)}\n`);
  for (const name of ["daemon.log", "nowhere.log"]) expect(existsSync(path.join(daemon!.paseoHome, name))).toBe(false);
});

test("the daemon does not start with settings that make no sense", async () => {
  await expect(start({ level: "loud" })).rejects.toThrow();
  await expect(start({ files: {} })).rejects.toThrow();
});

test("other settings for the log need a restart", async () => {
  await start({ level: "info" }, { PASEO_LOG_FORMAT: "json" });
  const client = new DaemonClient({ url: daemon!.url });
  await client.connect();
  const log = { level: "warn", format: "pretty", file: { path: "own.log" } };
  await writeFile(path.join(daemon!.paseoHome, "config.json"), JSON.stringify({ version: 1, log }));
  const reloaded = await client.reloadDaemonConfig();
  expect(reloaded.restartRequiredPaths).toEqual(expect.arrayContaining(["log.file.path", "log.level"]));
  expect(reloaded.overrideControlledPaths).toEqual(["log.format"]);
  await client.close();
});
