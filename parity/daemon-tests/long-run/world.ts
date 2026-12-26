// The daemon of a long run, what it works on, and what went wrong so far.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon } from "../support/daemon-program.ts";

const TALKER = path.join(import.meta.dirname, "talker.cjs");
export const PROVIDERS = ["codex", "talker", "opencode"] as const;

export interface Project {
  folder: string;
  workspace: string;
}

export class World {
  readonly daemon: TestDaemon;
  readonly projects: Project[] = [];
  /** How often each thing went wrong, and the first time in full. */
  readonly problems = new Map<string, { count: number; first: string }>();
  /** How long each kind of request took in this round, in milliseconds. */
  times = new Map<string, number[]>();
  readonly #random: () => number;
  /** How often the program that holds the terminals was ended on purpose. */
  breaks = 0;
  /** When that happened the last time. */
  brokenAt = -Infinity;
  /** While the daemon is stopped on purpose, requests may fail. */
  interrupted = false;

  private constructor(daemon: TestDaemon, seed: number) {
    this.daemon = daemon;
    this.#random = randomNumbers(seed);
  }

  static async start(seed: number, temporary: string): Promise<World> {
    const daemon = await TestDaemon.start({
      opencode: true,
      providerOverrides: { talker: { extends: "acp", label: "Talker", command: [process.execPath, TALKER] } },
      // What programs leave behind for a moment shows up here.
      env: { TMPDIR: temporary },
    });
    const world = new World(daemon, seed);
    const client = await world.connect();
    for (const name of ["one", "two", "three"]) {
      const folder = makeProject(path.join(daemon.workDir, name));
      const { workspace, error } = await client.openProject(folder);
      if (!workspace) throw new Error(error ?? "The project did not open");
      world.projects.push({ folder, workspace: workspace.id });
    }
    await client.close();
    return world;
  }

  async connect({ url = this.daemon.url, reconnect = false } = {}): Promise<DaemonClient> {
    const quiet = { debug() {}, info() {}, warn() {}, error() {} };
    const client = new DaemonClient({
      url,
      logger: quiet,
      reconnect: { enabled: reconnect },
    });
    await client.connect();
    return client;
  }

  /** From 0 up to, but not including, `limit`. */
  number(limit: number): number {
    return Math.floor(this.#random() * limit);
  }

  pick<T>(from: readonly T[]): T {
    return from[this.number(from.length)]!;
  }

  /** Does something and remembers how long it took. */
  async timed<T>(kind: string, work: Promise<T>): Promise<T> {
    const began = performance.now();
    const result = await work;
    const times = this.times.get(kind) ?? [];
    times.push(performance.now() - began);
    this.times.set(kind, times);
    return result;
  }

  problem(what: string, details: unknown = ""): void {
    if (this.interrupted) return;
    const known = this.problems.get(what);
    if (known) known.count += 1;
    else {
      const text = details instanceof Error ? (details.stack ?? details.message) : String(details);
      this.problems.set(what, { count: 1, first: `${new Date().toISOString()} ${text}`.slice(0, 2_000) });
      console.log(`! ${what}: ${text.slice(0, 400)}`);
    }
  }
}

export function git(folder: string, ...args: string[]): string {
  const identity = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"];
  return execFileSync("/usr/bin/git", [...identity, ...args], { cwd: folder, encoding: "utf8", stdio: "pipe" });
}

function makeProject(folder: string): string {
  mkdirSync(folder, { recursive: true });
  for (let index = 0; index < 200; index++) {
    const place = path.join(folder, `part-${index % 10}`);
    mkdirSync(place, { recursive: true });
    writeFileSync(path.join(place, `file-${index}.txt`), `Line ${index}\n`.repeat(20));
  }
  git(folder, "init", "-q", "-b", "main");
  git(folder, "add", ".");
  git(folder, "commit", "-qm", "First");
  return folder;
}

/** The same numbers for the same seed, so that both daemons get much the same work (mulberry32). */
function randomNumbers(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
}
