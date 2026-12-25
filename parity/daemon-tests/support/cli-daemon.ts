// After Paseo 0.22.4, packages/cli/tests/helpers/test-daemon.ts, network.ts and local-cli.ts. The daemon is the one under
// test, and the command line program is the published one. No program of a provider and none for a code host is found
// unless a test puts one in its own PATH.
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { readDaemonInstance } from "@getpaseo/server/daemon-control";
import { refuseRealOnes } from "../../src/programs.ts";
import { claudeEnv, startModel } from "../stand-ins.mjs";
import { PASEO, withoutPaseo } from "./cli.ts";
import { DaemonClient } from "./daemon-client.ts";
import { claudeProgram, daemonUnderTest } from "./daemon-program.ts";

export interface TestDaemonContext {
  port: number;
  wsUrl: string;
  paseoHome: string;
  workDir: string;
  process: ChildProcess;
  stop: () => Promise<void>;
}

export interface CliResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

interface CliOptions {
  timeout?: number;
  cwd?: string;
  env?: NodeJS.ProcessEnv;
  /** Close the reading end of the output, as a launcher that discards it does. */
  closedStdout?: boolean;
  onStdout?: (output: string) => void;
  onStderr?: (output: string) => void;
}

const SPEECH_AND_RELAY_OFF = {
  PASEO_RELAY_ENABLED: "false",
  PASEO_LOCAL_SPEECH_AUTO_DOWNLOAD: "0",
  PASEO_DICTATION_ENABLED: "0",
  PASEO_VOICE_MODE_ENABLED: "0",
};

export async function createTempDirs(): Promise<{ paseoHome: string; workDir: string }> {
  const paseoHome = await mkdtemp(path.join(tmpdir(), "paseo-e2e-home-"));
  const workDir = await mkdtemp(path.join(tmpdir(), "paseo-e2e-work-"));
  await mkdir(path.join(paseoHome, "agents"));
  return { paseoHome, workDir };
}

interface StartOptions {
  port?: number;
  paseoHome?: string;
  workDir?: string;
  cwd?: string;
  timeout?: number;
  /** The variables to start from, in place of those of the test. */
  baseEnv?: NodeJS.ProcessEnv;
  env?: NodeJS.ProcessEnv;
  /** Install the real `claude`, with a scripted model, and the stand-ins for `codex` and `opencode`. */
  agents?: boolean;
}

export async function startTestDaemon(options: StartOptions = {}): Promise<TestDaemonContext> {
  const { paseoHome, workDir } =
    options.paseoHome && options.workDir
      ? { paseoHome: options.paseoHome, workDir: options.workDir }
      : await createTempDirs();
  const { command, args, cwd } = daemonUnderTest();
  const agents = options.agents ? await startAgents(paseoHome) : undefined;
  const env = {
    ...withoutPaseo(options.baseEnv ?? process.env),
    ...agents?.env,
    PATH: [...(agents?.programs ?? []), process.env.PATH].join(path.delimiter),
    ...SPEECH_AND_RELAY_OFF,
    PASEO_HOME: paseoHome,
    PASEO_LISTEN: `127.0.0.1:${options.port ?? 0}`,
    CI: "true",
    ...options.env,
    HOME: paseoHome,
  };
  refuseRealOnes(env);
  const program = spawn(command, args.map((arg) => path.resolve(cwd, arg)), {
    cwd: options.cwd,
    env,
    stdio: ["ignore", "pipe", "pipe"],
    detached: true,
  });
  let output = "";
  const keep = (chunk: Buffer) => (output = (output + chunk.toString()).slice(-256 * 1024));
  program.stdout.on("data", keep);
  program.stderr.on("data", keep);

  const stop = async () => {
    await end(program);
    await agents?.stop();
    await rm(paseoHome, { recursive: true, force: true });
    await rm(workDir, { recursive: true, force: true });
  };
  try {
    const port = await publishedPort(program, paseoHome, options.timeout ?? 30_000);
    return { port, wsUrl: `ws://127.0.0.1:${port}`, paseoHome, workDir, process: program, stop };
  } catch (error) {
    await stop();
    throw new Error(`The daemon did not get ready: ${error}\n${output}`, { cause: error });
  }
}

async function startAgents(paseoHome: string) {
  const folder = path.join(paseoHome, "programs");
  await mkdir(folder);
  const model = await startModel({ paseoReplies: true });
  const script = (name: string, command: string) =>
    writeFile(path.join(folder, name), `#!/bin/sh\nexec ${command} "$@"\n`, { mode: 0o755 });
  await script("claude", `"${claudeProgram()}"`);
  for (const [name, file] of [
    ["codex", "codex.ts"],
    ["opencode", "opencode-cli.ts"],
  ]) {
    await script(name, `"${process.execPath}" "${path.join(import.meta.dirname, "../stand-ins", file)}"`);
  }
  return { programs: [folder], env: claudeEnv(model, path.join(paseoHome, ".claude")), stop: () => model.stop() };
}

async function publishedPort(program: ChildProcess, paseoHome: string, limit: number): Promise<number> {
  for (const deadline = Date.now() + limit; Date.now() < deadline; await delay(50)) {
    if (program.exitCode !== null) throw new Error(`it ended with ${program.exitCode}`);
    const instance = await readDaemonInstance(paseoHome);
    if (instance?.listen) return Number(new URL(`http://${instance.listen}`).port);
  }
  throw new Error(`no address within ${limit} ms`);
}

async function end(program: ChildProcess): Promise<void> {
  if (program.pid === undefined || program.exitCode !== null || program.signalCode !== null) return;
  const { pid } = program;
  const exited = once(program, "exit");
  signalGroup(pid, "SIGTERM");
  await Promise.race([exited, delay(5_000, undefined, { ref: false })]);
  signalGroup(pid, "SIGKILL");
}

function signalGroup(pid: number, signal: NodeJS.Signals): void {
  try {
    process.kill(-pid, signal);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ESRCH") throw error;
  }
}

export function runPaseoCli(
  daemon: Pick<TestDaemonContext, "paseoHome" | "workDir">,
  args: string[],
  options: CliOptions = {},
): Promise<CliResult> {
  const timeout = options.timeout ?? 60_000;
  return new Promise((resolve, reject) => {
    const program = spawn(process.execPath, [...PASEO, ...args], {
      cwd: options.cwd ?? daemon.workDir,
      env: {
        ...withoutPaseo(process.env),
        PATH: process.env.PATH,
        ...SPEECH_AND_RELAY_OFF,
        PASEO_HOME: daemon.paseoHome,
        ...options.env,
        HOME: daemon.paseoHome,
      },
      stdio: ["ignore", "pipe", "pipe"],
      detached: true,
    });
    let stdout = "";
    let stderr = "";
    if (options.closedStdout) program.stdout.destroy();
    program.stdout.on("data", (chunk: Buffer) => {
      stdout += chunk.toString();
      options.onStdout?.(stdout);
    });
    program.stderr.on("data", (chunk: Buffer) => {
      stderr += chunk.toString();
      options.onStderr?.(stderr);
    });
    const timer = setTimeout(() => {
      if (program.pid) signalGroup(program.pid, "SIGKILL");
      reject(new Error(`CLI command timed out after ${timeout} ms: paseo ${args.join(" ")}\n${stderr}`));
    }, timeout);
    program.once("error", reject);
    program.once("close", (code) => {
      clearTimeout(timer);
      resolve({ exitCode: code ?? 1, stdout, stderr });
    });
  });
}

/** A daemon, with a function that runs a command against it. */
export async function createE2ETestContext(options?: StartOptions) {
  const daemon = await startTestDaemon(options);
  return { ...daemon, paseo: (args: string[], more?: CliOptions) => runPaseoCli(daemon, args, more) };
}

/** For the few things that a test does without the command line. */
export async function connectToDaemon({ port }: Pick<TestDaemonContext, "port">): Promise<DaemonClient> {
  const client = new DaemonClient({ url: `ws://127.0.0.1:${port}/ws`, reconnect: { enabled: false } });
  await client.connect();
  return client;
}
