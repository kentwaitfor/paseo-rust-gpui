/** Processor time and memory of a daemon and everything it starts. */
import { execFile } from "node:child_process";
import { accessSync, constants, mkdirSync, readFileSync, rmdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import type { DaemonProgram } from "./daemon.ts";

const PEAK_EVERY_MS = 100;
/** The shell moves itself into the group and then becomes the program, so the process ID stays the same. */
const ENTER = 'echo $$ > "$0" && exec "$@"';

export interface Usage {
  memoryMb: number;
  cpuMs: number;
  processes: number;
}

export interface Meter {
  /** The program to start in place of the given one, so that it can be measured. */
  readonly program: DaemonProgram;
  /** What the daemon with this process ID uses. It is null before the start, when there is nothing to count. */
  usage(root: number | null): Promise<Usage>;
  /** Starts watching for the highest memory. The result ends it, or is null where it can't be measured. */
  watchPeak(): () => number | null;
  /** The names of all processes that still run, or null where the ones without a parent can't be found. */
  running(): string[] | null;
  /** How many processes the system ended because the machine had no memory left, or null where that can't be told. */
  outOfMemory(): number | null;
  /** Ends whatever still runs, where that can be found. */
  endAll(): Promise<void>;
  close(): Promise<void>;
}

export function createMeter(program: DaemonProgram, name: string, cores?: string): Meter {
  if (process.platform === "linux") return new GroupMeter(program, name, cores);
  if (cores) throw new Error("Cores can only be chosen on Linux");
  return new ProcessListMeter(program);
}

/** Memory is resident memory here, so what two processes share counts twice. */
class ProcessListMeter implements Meter {
  readonly program: DaemonProgram;

  constructor(program: DaemonProgram) {
    this.program = program;
  }

  async usage(root: number | null): Promise<Usage> {
    if (root === null) return { memoryMb: 0, cpuMs: 0, processes: 0 };
    const { stdout } = await promisify(execFile)("ps", ["-axo", "pid=,ppid=,rss=,time="]);
    const rows = stdout
      .trim()
      .split("\n")
      .map((line) => line.trim().split(/\s+/) as [string, string, string, string]);
    const tree = new Set([String(root)]);
    for (let size = 0; size !== tree.size; ) {
      size = tree.size;
      for (const [pid, parent] of rows) if (tree.has(parent)) tree.add(pid);
    }
    const mine = rows.filter(([pid]) => tree.has(pid));
    return {
      memoryMb: mine.reduce((sum, [, , rss]) => sum + Number(rss), 0) / 1024,
      cpuMs: mine.reduce((sum, [, , , time]) => sum + clockMs(time), 0),
      processes: mine.length,
    };
  }

  watchPeak(): () => null {
    return () => null;
  }

  running(): null {
    return null;
  }

  outOfMemory(): null {
    return null;
  }

  async endAll(): Promise<void> {}

  async close(): Promise<void> {}
}

/** Reads [[days-]hours:]minutes:seconds[.fraction]. */
function clockMs(time: string): number {
  const [clock = "0", days = "0"] = time.split("-").reverse();
  return (Number(days) * 86_400 + clock.split(":").reduce((sum, part) => sum * 60 + Number(part), 0)) * 1000;
}

/**
 * Runs the program in a control group of its own. The kernel then also counts children that have
 * ended, and finds the ones that left their parent.
 */
class GroupMeter implements Meter {
  readonly program: DaemonProgram;
  readonly #folder: string;

  constructor(program: DaemonProgram, name: string, cores?: string) {
    this.#folder = path.join(delegatedFolder(), name);
    mkdirSync(this.#folder);
    const pinned = cores ? ["taskset", "-c", cores] : [];
    this.program = {
      ...program,
      command: "/bin/sh",
      args: ["-c", ENTER, this.#file("cgroup.procs"), ...pinned, program.command, ...program.args],
    };
  }

  /** Memory is the proportional set size: pages that several processes share are divided among them. */
  async usage(): Promise<Usage> {
    const pids = this.#pids();
    let memoryKb = 0;
    let processes = 0;
    for (const pid of pids) {
      const rollup = unlessGone(() => readFileSync(`/proc/${pid}/smaps_rollup`, "utf8"));
      if (rollup === null) continue;
      memoryKb += field(rollup, "Pss:");
      processes += 1;
    }
    return { memoryMb: memoryKb / 1024, cpuMs: field(this.#read("cpu.stat"), "usage_usec") / 1000, processes };
  }

  /** Only memory of the processes themselves. The kernel's own highest value also counts the file cache. */
  watchPeak(): () => number {
    let highest = 0;
    const sample = () => {
      highest = Math.max(highest, field(this.#read("memory.stat"), "anon"));
    };
    sample();
    const timer = setInterval(sample, PEAK_EVERY_MS);
    return () => {
      clearInterval(timer);
      return highest / 2 ** 20;
    };
  }

  running(): string[] {
    return this.#pids().flatMap((pid) => {
      const words = unlessGone(() => readFileSync(`/proc/${pid}/cmdline`, "utf8"));
      return words === null ? [] : [words.replaceAll("\0", " ").trim()];
    });
  }

  outOfMemory(): number {
    return field(this.#read("memory.events"), "oom_kill");
  }

  async endAll(): Promise<void> {
    writeFileSync(this.#file("cgroup.kill"), "1");
    // A process that is about to end is already missing from cgroup.procs, but the folder can't go yet.
    while (field(this.#read("cgroup.events"), "populated") > 0) await delay(10);
  }

  async close(): Promise<void> {
    await this.endAll();
    rmdirSync(this.#folder);
  }

  #pids(): string[] {
    return this.#read("cgroup.procs").split("\n").filter(Boolean);
  }

  #read(name: string): string {
    return readFileSync(this.#file(name), "utf8");
  }

  #file(name: string): string {
    return path.join(this.#folder, name);
  }
}

/** The group above this program's own, if systemd left it to us and counts memory there. */
function delegatedFolder(): string {
  const own = readFileSync("/proc/self/cgroup", "utf8").match(/^0::(.+)$/m)?.[1] ?? "/";
  const folder = path.join("/sys/fs/cgroup", path.dirname(own));
  try {
    accessSync(path.join(folder, "cgroup.procs"), constants.W_OK);
    const available = readFileSync(path.join(folder, "cgroup.controllers"), "utf8").split(/\s+/);
    if (!available.includes("memory")) throw new Error("no memory controller");
    writeFileSync(path.join(folder, "cgroup.subtree_control"), "+memory");
  } catch (cause) {
    throw new Error("On Linux this needs a control group of its own. parity/README.md has the command", { cause });
  }
  return folder;
}

function field(text: string, name: string): number {
  const line = text.split("\n").find((candidate) => candidate.split(/\s+/)[0] === name);
  if (!line) throw new Error(`The system does not report ${name}`);
  return Number(line.split(/\s+/)[1]);
}

/** A process may end between listing and reading it. */
function unlessGone<T>(read: () => T): T | null {
  try {
    return read();
  } catch (error) {
    if (["ENOENT", "ESRCH"].includes((error as NodeJS.ErrnoException).code ?? "")) return null;
    throw error;
  }
}
