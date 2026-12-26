// After Paseo 0.22.4, packages/server/src/server/test-utils/cli.ts and packages/cli/tests/helpers/local-cli.ts. The
// command line program is the published one.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { readDaemonInstance } from "@getpaseo/server/daemon-control";
import { refuseRealOnes, refuseWithoutAddress, withoutProviders } from "../../src/programs.ts";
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
  if (process.env.PARITY_DAEMON && args[0] === "daemon" && args[1] === "start") return startLocalDaemon(env);
  return run(args, local(env), cwd, 60_000);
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
