// After Paseo 0.22.4, packages/cli/tests/46-daemon-terminal-worker-upgrade.test.ts. There, two installations of npm
// packages take turns. The Rust daemon is one program, so here two copies of it do, and the original is not tested.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync } from "node:fs";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { runLocalPaseo, startLocalDaemon } from "../../support/cli.ts";

const program = process.env.PARITY_DAEMON;
const WAIT = { timeout: 15_000, interval: 100 };
const CURRENT = 1;

interface WorkerRecord {
  pid: number;
  protocolVersion: number;
  runtime: string | null;
  terminals: { id: string; pid: number }[];
}

let root: string;
let home: string;
let work: string;
let values = 0;

beforeEach(async () => {
  root = await realpath(await mkdtemp(join(tmpdir(), "paseo-upgrade-")));
  home = join(root, "home");
  work = join(root, "work");
  for (const folder of [home, work]) mkdirSync(folder);
});

afterEach(async () => {
  await runLocalPaseo(["daemon", "stop", "--home", home, "--force"], env());
  await rm(root, { recursive: true, force: true });
});

function env(): Record<string, string> {
  return { PASEO_HOME: home, PASEO_LISTEN: "127.0.0.1:0", PASEO_RELAY_ENABLED: "false", SHELL: "/bin/sh" };
}

/** Starts a copy of the daemon with this name. */
async function start(name: string, more: Record<string, string> = {}): Promise<void> {
  const command = join(root, name);
  if (!existsSync(command)) copyFileSync(program!, command);
  const own = { ...env(), PASEO_CLI: `/cli/${name}`, PASEO_COPY_TERMINAL_WORKER: "1", ...more };
  const started = await startLocalDaemon(own, { name, command, args: [], cwd: root });
  expect(started).toMatchObject({ exitCode: 0 });
}

async function paseo(...args: string[]): Promise<string> {
  const result = await runLocalPaseo(args, env());
  assert.equal(result.exitCode, 0, `${args.join(" ")}: ${result.stdout}${result.stderr}`);
  return result.stdout;
}

async function open(name: string): Promise<{ id: string; pid: number }> {
  const { id } = JSON.parse(await paseo("terminal", "create", "--cwd", work, "--name", name, "--json"));
  return { id, pid: Number(await value(id, "$")) };
}

/** A variable in the shell of a terminal. */
async function value(terminal: string, variable: string): Promise<string> {
  values += 1;
  const file = join(work, `value-${values}`);
  const line = `printf %s "$${variable}" > ${file}.tmp; mv ${file}.tmp ${file}`;
  await paseo("terminal", "send-keys", terminal, "-l", line);
  await paseo("terminal", "send-keys", terminal, "Enter");
  await vi.waitFor(() => assert(existsSync(file)), WAIT);
  return readFileSync(file, "utf8");
}

async function listed(): Promise<string[]> {
  return JSON.parse(await paseo("terminal", "ls", "--all", "--json")).map((one: { id: string }) => one.id);
}

function workers(): WorkerRecord[] {
  const folder = join(home, "terminal-worker");
  const names = readdirSync(folder).filter((name) => /^\d+\.json$/.test(name));
  return names.map((name) => JSON.parse(readFileSync(join(folder, name), "utf8")));
}

function copies(): string[] {
  const folder = join(home, "terminal-worker");
  return readdirSync(folder).filter((name) => existsSync(join(folder, name, "paseo-terminal-worker-runtime.json")));
}

function isAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

async function expectNothingLeft(...pids: number[]): Promise<void> {
  await vi.waitFor(() => expect(pids.filter(isAlive)).toEqual([]), WAIT);
  expect(workers()).toEqual([]);
  expect(copies()).toEqual([]);
}

/** Leaves a worker that says it has this version, with a terminal. */
async function leaveWorker(version: number) {
  await start("a", { PASEO_TERMINAL_WORKER_PROTOCOL_OVERRIDE: String(version) });
  const terminal = await open("old");
  const [worker] = workers();
  expect(worker.protocolVersion).toBe(version);
  await paseo("daemon", "stop", "--home", home, "--keep-terminals");
  return { terminal, worker };
}

const rust = { skip: !program, timeout: 120_000 };

test("a worker survives the end of the program that started it", rust, async () => {
  await start("a");
  const first = await open("first");
  const [worker] = workers();
  const command = execFileSync("ps", ["-ww", "-o", "command=", "-p", String(worker.pid)], { encoding: "utf8" });
  expect(command).toContain(join(home, "terminal-worker", worker.runtime!));
  expect(await value(first.id, "PASEO_CLI")).toBe("/cli/a");

  await paseo("daemon", "stop", "--home", home, "--keep-terminals");
  renameSync(join(root, "a"), join(root, "gone"));
  await start("b");
  expect(workers().map((one) => one.pid)).toEqual([worker.pid]);
  expect(await listed()).toContain(first.id);
  const second = await open("second");
  expect(await value(second.id, "PASEO_CLI")).toBe("/cli/b");
  expect(await value(first.id, "PASEO_CLI")).toBe("/cli/a");
  await paseo("daemon", "stop", "--home", home);
  await expectNothingLeft(first.pid, second.pid, worker.pid);
});

test("a worker that is too old ends before there are new terminals", rust, async () => {
  const { terminal, worker } = await leaveWorker(CURRENT - 2);
  await start("b");
  await vi.waitFor(() => expect([worker.pid, terminal.pid].filter(isAlive)).toEqual([]), WAIT);
  expect(await listed()).toEqual([]);
  const next = await open("new");
  const [current] = workers();
  expect(workers()).toHaveLength(1);
  expect(current).toMatchObject({ protocolVersion: CURRENT, terminals: [{ id: next.id }] });
  await paseo("daemon", "stop", "--home", home);
  await expectNothingLeft(next.pid, current.pid);
});

test("the worker of the version before keeps its terminals and gets no new ones", rust, async () => {
  const { terminal, worker } = await leaveWorker(CURRENT - 1);
  await start("b");
  expect(await listed()).toEqual([terminal.id]);
  const next = await open("new");
  const other = workers().find((one) => one.pid !== worker.pid)!;
  expect(other.terminals.map((one) => one.id)).toEqual([next.id]);
  expect(await value(terminal.id, "PASEO_CLI")).toBe("/cli/a");
  // It ends with its last terminal.
  await paseo("terminal", "kill", terminal.id);
  await vi.waitFor(() => expect(workers().map((one) => one.pid)).toEqual([other.pid]), WAIT);
  await vi.waitFor(() => expect(isAlive(worker.pid)).toBe(false), WAIT);
  expect(await listed()).toEqual([next.id]);
  await paseo("daemon", "stop", "--home", home);
  await expectNothingLeft(next.pid, other.pid);
});

test("the worker of a newer daemon is left running and reported", rust, async () => {
  const { terminal, worker } = await leaveWorker(CURRENT + 1);
  await start("b");
  for (const args of [["terminal", "ls", "--all"], ["terminal", "create", "--cwd", work]]) {
    const refused = await runLocalPaseo([...args, "--json"], env());
    expect(refused.exitCode).not.toBe(0);
    expect(refused.stdout + refused.stderr).toMatch(/held by a newer Paseo/);
  }
  expect(await paseo("daemon", "status", "--home", home)).toMatch(/terminals: Terminals are held by a newer Paseo/);
  expect(isAlive(terminal.pid)).toBe(true);
  expect(workers().map((one) => one.pid)).toEqual([worker.pid]);
  await paseo("daemon", "stop", "--home", home);
  await expectNothingLeft(terminal.pid, worker.pid);
});
