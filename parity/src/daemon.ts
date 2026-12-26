import { spawn, type ChildProcess } from "node:child_process";
import { randomInt } from "node:crypto";
import { once } from "node:events";
import { closeSync, openSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createServer, type Server } from "node:net";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { WebSocket } from "ws";
import { refuseRealOnes, systemPrograms } from "./programs.ts";

/** How to launch a daemon. Any program that honours the PASEO_* variables below fits. */
export interface DaemonProgram {
  name: string;
  command: string;
  args: string[];
  cwd: string;
}

export function originalDaemon(): DaemonProgram {
  const require = createRequire(import.meta.url);
  let root = path.dirname(require.resolve("@getpaseo/server"));
  while (path.basename(root) !== "server" || path.basename(path.dirname(root)) !== "@getpaseo") {
    root = path.dirname(root);
  }
  return {
    name: `paseo-${JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version}`,
    command: process.execPath,
    args: ["dist/scripts/supervisor-entrypoint.js"],
    cwd: root,
  };
}

/** The original behaves differently on a Mac, so each system has recordings of its own. */
export function captureFolder(platform: NodeJS.Platform = process.platform): string {
  const system = platform === "darwin" ? "-macos" : "";
  return path.join(import.meta.dirname, "..", "captures", `${originalDaemon().name}${system}`);
}

/** Speech off, as in Paseo's own browser tests: otherwise the daemon downloads models. */
const SPEECH_OFF = {
  PASEO_DICTATION_ENABLED: "0",
  PASEO_VOICE_MODE_ENABLED: "0",
  PASEO_DICTATION_STT_PROVIDER: "openai",
  PASEO_VOICE_TURN_DETECTION_PROVIDER: "openai",
  PASEO_VOICE_STT_PROVIDER: "openai",
  PASEO_VOICE_TTS_PROVIDER: "openai",
};

export interface DaemonOptions {
  userHome: string;
  logFile: string;
  env?: Record<string, string>;
  /** Fixed only where the port is visible, as in screenshots. */
  port?: number;
  /** Listen on all interfaces, not only for this machine. */
  everywhere?: boolean;
  /** How long a start may take. */
  startLimitMs?: number;
}

export class Daemon {
  readonly port: number;
  readonly #program: DaemonProgram;
  readonly #options: DaemonOptions;
  #child: ChildProcess | null = null;

  private constructor(program: DaemonProgram, options: DaemonOptions, port: number) {
    this.#program = program;
    this.#options = options;
    this.port = port;
  }

  static async start(program: DaemonProgram, options: DaemonOptions): Promise<Daemon> {
    const daemon = new Daemon(program, options, options.port ?? (await freePort()));
    await daemon.#launch();
    return daemon;
  }

  async restart(): Promise<void> {
    await this.stop();
    await this.#launch();
  }

  async stop(): Promise<void> {
    const child = this.#child;
    this.#child = null;
    if (!child?.pid) return;
    if (child.exitCode === null && child.signalCode === null) {
      child.kill("SIGTERM");
      const exited = once(child, "exit").then(() => true);
      const stopped = await Promise.race([exited, delay(10_000, false, { ref: false })]);
      killGroup(child.pid);
      if (!stopped) throw new Error(`${this.#program.name} did not stop within 10 s of SIGTERM`);
    }
  }

  async #launch(): Promise<void> {
    const { userHome, logFile, env, startLimitMs = 30_000 } = this.#options;
    // Only these variables reach the daemon, so nothing from the host leaks into a recording.
    const all = {
      PATH: systemPrograms(),
      HOME: userHome,
      SHELL: "/bin/sh",
      LANG: "C.UTF-8",
      TZ: "UTC",
      PS1: "$ ",
      NODE_ENV: "development",
      PASEO_NODE_ENV: "development",
      PASEO_HOME: path.join(userHome, ".paseo"),
      PASEO_LISTEN: `${this.#options.everywhere ? "0.0.0.0" : "127.0.0.1"}:${this.port}`,
      PASEO_SERVER_ID: "srv_parity",
      PASEO_RELAY_ENABLED: "0",
      ...SPEECH_OFF,
      ...env,
    };
    refuseRealOnes(all);
    const log = openSync(logFile, "a");
    const child = spawn(this.#program.command, this.#program.args, {
      cwd: this.#program.cwd,
      detached: true,
      stdio: ["ignore", log, log],
      env: all,
    });
    closeSync(log);
    this.#child = child;
    const deadline = Date.now() + startLimitMs;
    try {
      while (!(await this.#answers())) {
        if (child.exitCode !== null) throw new Error(`Daemon exited at startup. See ${logFile}`);
        if (Date.now() > deadline) throw new Error(`Daemon not ready after ${startLimitMs / 1000} s. See ${logFile}`);
        await delay(10);
      }
    } catch (error) {
      // Nobody else knows of it, so it would run on forever.
      await this.stop().catch(() => killGroup(child.pid!));
      throw error;
    }
  }

  /** The process that was started. Its children do part of the work. */
  get pid(): number {
    if (!this.#child?.pid) throw new Error("The daemon is not running");
    return this.#child.pid;
  }

  get url(): string {
    return `ws://127.0.0.1:${this.port}/ws`;
  }

  /** The daemon serves HTTP before it accepts WebSockets, so only a completed upgrade counts. */
  async #answers(): Promise<boolean> {
    const socket = new WebSocket(this.url, { handshakeTimeout: 1_000 });
    try {
      await once(socket, "open");
      socket.close();
      await once(socket, "close");
      return true;
    } catch {
      return false;
    }
  }
}

/** Below the ports that systems hand out by themselves, so nothing takes one by chance. */
const CLAIMS = { first: 20_000, count: 4_000 };

/**
 * A port that no other test gets while this process runs, also while no daemon listens there. The process holds the
 * port before it as its claim, which the system takes back when the process ends.
 */
export async function freePort(): Promise<number> {
  for (let attempt = 0; attempt < 100; attempt++) {
    const claimed = CLAIMS.first + 2 * randomInt(CLAIMS.count);
    const claim = await listen(claimed);
    if (!claim) continue;
    const server = await listen(claimed + 1);
    if (server) {
      server.close();
      await once(server, "close");
      claim.unref();
      return claimed + 1;
    }
    claim.close();
  }
  throw new Error("no free port for a test daemon");
}

async function listen(port: number): Promise<Server | null> {
  const server = createServer().listen(port, "127.0.0.1");
  try {
    await once(server, "listening");
    return server;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "EADDRINUSE") return null;
    throw error;
  }
}

/** Removes helpers the daemon left in its own process group. Terminals run in another group. */
function killGroup(pid: number): void {
  try {
    process.kill(-pid, "SIGKILL");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ESRCH") throw error;
  }
}
