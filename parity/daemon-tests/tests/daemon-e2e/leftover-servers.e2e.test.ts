// A daemon ends the OpenCode server that an earlier one left behind, and nothing else.
// This is our own test. It compares the port with Paseo 0.22.4. The server is only a program of this test.
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { afterEach, beforeEach, expect, test } from "vitest";
import { TestDaemon } from "../../support/daemon-program.ts";

const ARGUMENTS = ["serve", "--port", "1"];

let root: string;
let program: string;
let started: ChildProcess[];

beforeEach(() => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "leftover-servers-")));
  program = path.join(root, "opencode");
  writeFileSync(program, `#!${process.execPath}\nsetInterval(() => {}, 1000);\n`, { mode: 0o755 });
  started = [];
});

afterEach(() => {
  for (const child of started) child.kill("SIGKILL");
  rmSync(root, { recursive: true, force: true });
});

function start(): ChildProcess {
  const child = spawn(program, ARGUMENTS, { detached: true, stdio: "ignore" });
  started.push(child);
  return child;
}

const ends = (child: ChildProcess) => child.exitCode !== null || child.signalCode !== null;

/** Writes the record that a daemon keeps while its server runs. */
function record(id: string, { pid }: ChildProcess, startedAt?: string): string {
  // `ps` writes the time in the local time zone, and that of the daemon under test is UTC.
  const env = { ...process.env, LC_ALL: "C", TZ: "UTC" };
  const column = (name: string) =>
    execFileSync("ps", ["-ww", "-p", String(pid), "-o", `${name}=`], { encoding: "utf8", env }).trim();
  const folder = path.join(root, "home", ".paseo", "runtime", "managed-processes");
  mkdirSync(folder, { recursive: true });
  const file = path.join(folder, `${id}.json`);
  const content = {
    id,
    owner: { provider: "opencode", kind: "helper-server" },
    pid,
    command: program,
    args: ARGUMENTS,
    metadata: { port: 1 },
    identity: { commandLine: column("command"), startedAt: startedAt ?? column("lstart") },
    createdAt: new Date().toISOString(),
  };
  writeFileSync(file, JSON.stringify(content));
  return file;
}

test("a server that a crash left behind is ended, and another program with the number of one is not", async () => {
  const [left, other, unknown] = [start(), start(), start()];
  await delay(200);
  const records = [record("left", left), record("other", other, "Sat Jun 20 10:30:40 2020")];
  const daemon = await TestDaemon.start({ paseoHomeRoot: path.join(root, "home") });
  try {
    await expect.poll(() => records.map((file) => existsSync(file)), { timeout: 10_000 }).toEqual([false, false]);
    await expect.poll(() => ends(left), { timeout: 5_000 }).toBe(true);
    expect([other, unknown].map(ends)).toEqual([false, false]);
  } finally {
    await daemon.close();
  }
}, 30_000);
