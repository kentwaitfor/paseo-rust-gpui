// After Paseo 0.22.4, packages/server/src/server/test-utils/cli.ts and packages/cli/tests/helpers/local-cli.ts. The
// command line program is the published one.
import { type ChildProcessByStdio, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { Readable, Writable } from "node:stream";
import { setTimeout as delay } from "node:timers/promises";
import { readDaemonInstance } from "@getpaseo/server/daemon-control";
import * as pty from "node-pty";
import { refuseHostedRelay, refuseRealOnes, refuseWithoutAddress, withoutProviders } from "../../src/programs.ts";
import { daemonUnderTest, type TestDaemon } from "./daemon-program.ts";

const CLI = path.join(import.meta.dirname, "../../node_modules/@getpaseo/cli/bin/paseo");
/** How to start the command line program so that it cannot reach the user's own Paseo. */
export const PASEO = ["--import", path.join(import.meta.dirname, "kept-away.mjs"), CLI];

interface CliOptions {
  daemon: Pick<TestDaemon, "port" | "paseoHome">;
  args: string[];
  cwd?: string;
  /** The agent that runs the command. */
  agentId?: string;
}

interface CliResult {
  exitCode: number | null;
  stdout: string;
  stderr: string;
}

export function runPaseoCli({ daemon, args, cwd, agentId }: CliOptions): Promise<CliResult> {
  const env = {
    ...withoutPaseo(process.env),
    PASEO_HOME: daemon.paseoHome,
    ...(agentId && { PASEO_AGENT_ID: agentId }),
  };
  return run(["--host", `127.0.0.1:${daemon.port}`, ...args], env, cwd, 20_000);
}

/** For commands that start and stop the daemon of a folder themselves, with `PASEO_HOME` in `env`. */
export async function runLocalPaseo(
  args: string[],
  env: NodeJS.ProcessEnv = {},
  cwd = userHome(),
): Promise<CliResult> {
  return run(args, local(env), cwd, 60_000);
}

/** Like [`runLocalPaseo`], for a command that asks its questions in a terminal. Each question gets the next answer. */
export async function answerLocalPaseo(
  args: string[],
  answers: Record<string, string>,
  env: NodeJS.ProcessEnv = {},
): Promise<{ exitCode: number; output: string }> {
  const all = local({ TERM: "xterm", ...env });
  refuseRealOnes(all);
  const terminal = pty.spawn(process.execPath, [...PASEO, ...args], { cols: 200, rows: 50, cwd: userHome(), env: all });
  const waiting = Object.entries(answers);
  let output = "";
  let read = 0;
  terminal.onData((data) => {
    output += data;
    const [question, answer] = waiting[0] ?? [];
    if (question === undefined || !output.slice(read).includes(question)) return;
    waiting.shift();
    read = output.length;
    terminal.write(`${answer}\r`);
  });
  const limit = setTimeout(() => terminal.kill("SIGKILL"), 60_000);
  const exitCode = await new Promise<number>((resolve) => terminal.onExit((end) => resolve(end.exitCode)));
  clearTimeout(limit);
  if (waiting.length > 0) throw new Error(`The command did not ask "${waiting[0]![0]}":\n${output}`);
  return { exitCode, output };
}

function local(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return {
    ...withoutPaseo(process.env),
    // No provider program is in these folders, so the daemon finds none.
    PATH: withoutProviders("/usr/bin:/bin:/usr/sbin:/sbin"),
    ...env,
    HOME: userHome(),
  };
}

let localHome: string | undefined;

function userHome(): string {
  if (!localHome) {
    const home = mkdtempSync(path.join(tmpdir(), "paseo-test-cli-os-home-"));
    process.once("exit", () => rmSync(home, { recursive: true, force: true }));
    localHome = home;
  }
  return localHome;
}

/** The daemon under test as a program of the test itself, with `env` and what is not Paseo's of the test's own. */
export function spawnDaemon(env: NodeJS.ProcessEnv, detached = false): ChildProcessByStdio<null, Readable, Readable> {
  const { command, args, cwd } = daemonUnderTest();
  const all = { ...withoutPaseo(process.env), HOME: env.PASEO_HOME, ...env };
  refuseRealOnes(all);
  refuseWithoutAddress(all);
  return spawn(command, args.map((arg) => path.resolve(cwd, arg)), { env: all, stdio: ["ignore", "pipe", "pipe"], detached });
}

/** Only the worker of the daemon under test, which no supervisor and no lock file knows. */
export function spawnWorker(env: NodeJS.ProcessEnv, options: string[] = []): ChildProcessByStdio<Writable, Readable, Readable> {
  const { command, cwd } = daemonUnderTest();
  const worker = process.env.PARITY_DAEMON ? ["worker"] : [path.join(cwd, "dist/server/server/daemon-worker.js")];
  const all = { ...withoutPaseo(process.env), HOME: env.PASEO_HOME, ...env };
  refuseRealOnes(all);
  refuseWithoutAddress(all);
  if (options.includes("--relay")) refuseHostedRelay(all);
  // The worker of the Rust daemon ends with its input.
  return spawn(command, [...worker, ...options], { env: all, stdio: "pipe" });
}

/** What `paseo daemon start` does, with the daemon under test. */
export async function startLocalDaemon(
  env: NodeJS.ProcessEnv,
  { command, args } = daemonUnderTest(),
): Promise<CliResult> {
  const home = env.PASEO_HOME;
  if (!home) throw new Error("The daemon needs a folder of its own");
  const all = local(env);
  refuseRealOnes(all);
  refuseWithoutAddress(all);
  const child = spawn(command, args, { cwd: home, env: all, detached: true, stdio: "ignore" });
  child.unref();
  for (const deadline = Date.now() + 30_000; Date.now() < deadline; await delay(50)) {
    const instance = await readDaemonInstance(home);
    if (instance?.pid === child.pid && instance?.listen) return { exitCode: 0, stdout: "", stderr: "" };
    if (child.exitCode !== null) break;
  }
  return { exitCode: child.exitCode ?? 1, stdout: "", stderr: "the daemon did not get ready" };
}

export function withoutPaseo(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return Object.fromEntries(Object.entries(env).filter(([key]) => !key.startsWith("PASEO_")));
}

function run(args: string[], env: NodeJS.ProcessEnv, cwd: string | undefined, timeout: number): Promise<CliResult> {
  return new Promise((resolve, reject) => {
    refuseRealOnes(env);
    const child = spawn(process.execPath, [...PASEO, ...args], {
      cwd,
      env,
      stdio: ["ignore", "pipe", "pipe"],
      timeout,
      killSignal: "SIGKILL",
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk: Buffer) => (stdout += chunk.toString()));
    child.stderr.on("data", (chunk: Buffer) => (stderr += chunk.toString()));
    child.once("error", reject);
    child.once("close", (exitCode, signal) => {
      if (signal) reject(new Error(`CLI exited on ${signal}:\n${stdout}\n${stderr}`));
      else resolve({ exitCode, stdout, stderr });
    });
  });
}
