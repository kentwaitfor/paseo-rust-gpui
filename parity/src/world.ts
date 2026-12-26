import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readdir, readFile, realpath, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { WebSocket } from "ws";
import { Daemon, type DaemonProgram } from "./daemon.ts";
import type { Json } from "./frames.ts";
import { Recorder } from "./recorder.ts";
import { sandboxed } from "./sandbox.ts";

const run = promisify(execFile);

const GIT_ENV = {
  PATH: process.env.PATH,
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_SYSTEM: "/dev/null",
  GIT_AUTHOR_NAME: "Parity",
  GIT_AUTHOR_EMAIL: "parity@example.invalid",
  GIT_COMMITTER_NAME: "Parity",
  GIT_COMMITTER_EMAIL: "parity@example.invalid",
  GIT_AUTHOR_DATE: "2026-01-01T00:00:00Z",
  GIT_COMMITTER_DATE: "2026-01-01T00:00:00Z",
};

export async function git(cwd: string, ...args: string[]): Promise<string> {
  return (await run("git", ["-C", cwd, ...args], { env: GIT_ENV })).stdout.trimEnd();
}

export interface ClientOptions {
  clientId?: string;
  password?: string;
  /** Sees each connection as it is made. */
  onSocket?: (socket: WebSocket) => void;
}

/** A client that has not connected yet and never connects again by itself. */
export function createClient(url: string, options: ClientOptions = {}): DaemonClient {
  return new DaemonClient({
    url,
    clientId: options.clientId ?? "parity-client",
    clientType: "cli",
    appVersion: "0.22.4",
    reconnect: { enabled: false },
    ...(options.password ? { password: options.password } : {}),
    webSocketFactory: (url: string, init?: { protocols?: string[]; headers?: Record<string, string> }) => {
      const socket = new WebSocket(url, init?.protocols, { headers: init?.headers });
      options.onSocket?.(socket);
      return socket as never;
    },
  });
}

/** Where a world lives. macOS reaches its temporary folder through a link, and git reports the real path. */
export async function worldFolder(label: string): Promise<string> {
  return path.join(await realpath(os.tmpdir()), "paseo-parity", label);
}

/** Logs, locks, sockets and process records. They exist only for the running process. */
const RUNTIME_FILES = /\.log(\.\d+)?$|\.(db-wal|db-shm|pid|sock|lock)$|^(run|terminal-worker)\//;

/** Paseo writes a file under such a name first, and then gives it its own. */
const UNFINISHED = /\.\d+(\.\d+)?\.[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}\.tmp$/;

/** One daemon in the sandbox, its empty home, a fixed git repository and the recorder in front of it. */
export class World {
  readonly root: string;
  readonly repo: string;
  readonly daemon: Daemon;
  readonly recorder: Recorder;
  readonly #clients: DaemonClient[] = [];

  private constructor(root: string, daemon: Daemon, recorder: Recorder) {
    this.root = root;
    this.repo = path.join(root, "repo");
    this.daemon = daemon;
    this.recorder = recorder;
  }

  static async create(
    program: DaemonProgram,
    label: string,
    env: Record<string, string> = {},
    port?: number,
  ): Promise<World> {
    const root = await worldFolder(label);
    await rm(root, { recursive: true, force: true });
    const repo = path.join(root, "repo");
    const userHome = path.join(root, "home");
    await mkdir(path.join(repo, "src"), { recursive: true });
    await mkdir(userHome, { recursive: true });
    await writeFile(path.join(repo, "README.md"), "# Parity fixture\n");
    await writeFile(path.join(repo, "src", "main.txt"), "one\ntwo\nthree\n");
    await git(repo, "init", "-q", "-b", "main");
    await git(repo, "add", ".");
    await git(repo, "commit", "-q", "-m", "First commit");
    const daemon = await Daemon.start(sandboxed(program), {
      userHome,
      logFile: path.join(root, "daemon.log"),
      env,
      ...(port ? { port } : {}),
    });
    return new World(root, daemon, await Recorder.start(daemon.port));
  }

  /** A client that has not connected yet. It goes through the recorder unless a URL is given. */
  client(
    options: { clientId?: string; password?: string } = {},
    url: string = this.recorder.url,
  ): DaemonClient {
    const client = createClient(url, options);
    this.#clients.push(client);
    return client;
  }

  /** A client whose messages are not recorded, for waiting on things without leaving a trace. */
  async observer(): Promise<DaemonClient> {
    const client = this.client({ clientId: "parity-observer" }, this.daemon.url);
    await client.connect();
    return client;
  }

  /** Waits until the daemon has stopped sending, so that late messages are not cut off. */
  async settle(quietMs = 750): Promise<void> {
    const deadline = Date.now() + 10_000;
    let count = -1;
    while (count !== this.recorder.frames.length) {
      if (Date.now() > deadline) throw new Error("The daemon never stopped sending messages");
      count = this.recorder.frames.length;
      await delay(quietMs);
    }
  }

  async connect(options: { clientId?: string; password?: string } = {}): Promise<DaemonClient> {
    const client = this.client(options);
    await client.connect();
    return client;
  }

  async dispose(): Promise<void> {
    await Promise.all(this.#clients.map((client) => client.close().catch(() => undefined)));
    await this.recorder.close();
    await this.daemon.stop();
  }

  /** What the daemon left on disk, apart from its logs and lock files. */
  async finalState(): Promise<Json> {
    const worktrees = (await git(this.repo, "worktree", "list", "--porcelain")).split("\n");
    return {
      branches: (await git(this.repo, "for-each-ref", "--format=%(refname) %(objectname)")).split("\n"),
      worktrees,
      status: (await git(this.repo, "status", "--porcelain")).split("\n").filter(Boolean),
      repoFiles: await fileHashes(this.repo, [".git"]),
      paseoHome: (await finishedFileNames(path.join(this.root, "home", ".paseo"))).filter(
        (name) => !RUNTIME_FILES.test(name),
      ),
    };
  }
}

async function fileNames(root: string, skip: string[] = []): Promise<string[]> {
  if (!existsSync(root)) return [];
  const names: string[] = [];
  const walk = async (dir: string): Promise<void> => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      if (skip.includes(entry.name)) continue;
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) await walk(full);
      else names.push(path.relative(root, full));
    }
  };
  await walk(root);
  return names.sort();
}

/**
 * The files in a folder, listed once more if one of them was just being written. If it is still unfinished
 * then, it was left behind and stays in the list.
 */
export async function finishedFileNames(root: string, waitMs = 1_000): Promise<string[]> {
  let names = await fileNames(root);
  for (let round = 0; round < 10; round++) {
    const unfinished = names.filter((name) => UNFINISHED.test(name));
    if (unfinished.length === 0) break;
    await delay(waitMs);
    names = await fileNames(root);
    if (unfinished.some((name) => names.includes(name))) break;
  }
  return names;
}

async function fileHashes(root: string, skip: string[]): Promise<Record<string, string>> {
  const hashes: Record<string, string> = {};
  for (const name of await fileNames(root, skip)) {
    hashes[name] = createHash("sha256").update(await readFile(path.join(root, name))).digest("hex");
  }
  return hashes;
}
