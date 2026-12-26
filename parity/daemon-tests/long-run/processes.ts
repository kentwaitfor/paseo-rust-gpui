// What a daemon and everything that it started use of the machine.
import { execFile } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);

export interface Process {
  pid: number;
  parent: number;
  /** When it began. Together with the id, it tells it from a later process with the same id. */
  began: string;
  /** Resident memory. */
  megabytes: number;
  /** Processor time so far. */
  seconds: number;
  command: string;
}

export interface Use {
  processes: number;
  megabytes: number;
  seconds: number;
  files: number;
  threads: number;
}

/** All processes of this machine. */
export async function processes(): Promise<Map<number, Process>> {
  const { stdout } = await run("/bin/ps", ["-axwwo", "pid=,ppid=,rss=,time=,lstart=,command="], {
    maxBuffer: 2 ** 26,
    env: { LANG: "C", LC_ALL: "C" },
  });
  const all = new Map<number, Process>();
  for (const line of stdout.split("\n")) {
    const found = /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\S+)\s+(\w+\s+\w+\s+\d+\s+[\d:]+\s+\d+)\s+(.*)$/.exec(line);
    if (!found) continue;
    const [, pid, parent, kilobytes, time, began, command] = found as unknown as string[];
    all.set(Number(pid), {
      pid: Number(pid),
      parent: Number(parent),
      began: began!,
      megabytes: Number(kilobytes) / 1024,
      seconds: inSeconds(time!),
      command: command!,
    });
  }
  return all;
}

/** From "days-hours:minutes:seconds", where the days and hours may be missing. */
function inSeconds(time: string): number {
  const [clock, days = "0"] = time.split("-").reverse() as [string, string?];
  return clock.split(":").reduce((sum, part) => sum * 60 + Number(part), 0) + Number(days) * 86_400;
}

/** Those that began with one of `roots`, and the roots themselves. */
export function descendants(all: Map<number, Process>, roots: number[]): Process[] {
  const found = new Set(roots.filter((pid) => all.has(pid)));
  for (let before = -1; before !== found.size; ) {
    before = found.size;
    for (const { pid, parent } of all.values()) if (found.has(parent)) found.add(pid);
  }
  return [...found].map((pid) => all.get(pid)!);
}

export async function use(list: Process[]): Promise<Use> {
  const counts = await Promise.all(list.map(({ pid }) => filesAndThreads(pid).catch(() => ({ files: 0, threads: 0 }))));
  const sum = (numbers: number[]) => numbers.reduce((total, number) => total + number, 0);
  return {
    processes: list.length,
    megabytes: Math.round(sum(list.map(({ megabytes }) => megabytes))),
    seconds: sum(list.map(({ seconds }) => seconds)),
    files: sum(counts.map(({ files }) => files)),
    threads: sum(counts.map(({ threads }) => threads)),
  };
}

async function filesAndThreads(pid: number): Promise<{ files: number; threads: number }> {
  if (process.platform === "linux") {
    const count = (name: string) => readdirSync(`/proc/${pid}/${name}`).length;
    return { files: count("fd"), threads: count("task") };
  }
  const lines = async (command: string, args: string[]) => {
    const { stdout } = await run(command, args, { maxBuffer: 2 ** 26 });
    return stdout.split("\n").filter(Boolean);
  };
  const [open, threads] = await Promise.all([
    lines("/usr/sbin/lsof", ["-nPp", String(pid)]),
    lines("/bin/ps", ["-M", "-p", String(pid)]),
  ]);
  // Only the numbered ones. The rest is the program itself and its libraries.
  return { files: open.filter((line) => /^\S+\s+\d+\s+\S+\s+\d+/.test(line)).length, threads: threads.length - 1 };
}

/** The size and the number of the files in a folder. A single file counts too. */
export function size(place: string): { megabytes: number; files: number } {
  if (!existsSync(place)) return { megabytes: 0, files: 0 };
  let [bytes, files] = [0, 0];
  const look = (at: string) => {
    try {
      const found = statSync(at);
      if (found.isDirectory()) for (const name of readdirSync(at)) look(path.join(at, name));
      else [bytes, files] = [bytes + found.size, files + 1];
    } catch {
      // It went away meanwhile.
    }
  };
  look(place);
  return { megabytes: Math.round((bytes / 2 ** 20) * 10) / 10, files };
}

export function lines(file: string): number {
  return existsSync(file) ? readFileSync(file, "utf8").split("\n").length - 1 : 0;
}
