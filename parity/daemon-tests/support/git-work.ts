// Counts the Git commands of a daemon from outside. Paseo's tests ask its own classes for that, inside its process.
import { execFileSync } from "node:child_process";
import { setTimeout as delay } from "node:timers/promises";
import type { GitCall, TestDaemon } from "./daemon-program.ts";

/** Runs Git for the test itself, with none of the user's or system's settings that matter. */
export function git(cwd: string, args: string[], input?: string): string {
  const env = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_TERMINAL_PROMPT: "0" };
  return execFileSync("git", args, { cwd, encoding: "utf8", input, env }).trim();
}

/** The name of a command, such as `status`. It may come after settings. */
export function gitOperation({ args }: GitCall): string {
  const words = args.split(" ");
  let index = 0;
  while (words[index] === "-c") index += 2;
  return words[index] ?? "";
}

/** Waits until the daemon has begun no Git command for this long. */
export async function gitIsQuiet(daemon: TestDaemon, quietMs = 1_500, timeoutMs = 30_000): Promise<void> {
  const until = Date.now() + timeoutMs;
  let count = daemon.gitCalls().length;
  let since = Date.now();
  while (Date.now() - since < quietMs) {
    if (Date.now() > until) throw new Error(`The daemon still runs Git after ${timeoutMs} ms`);
    await delay(50);
    const now = daemon.gitCalls().length;
    if (now !== count) since = Date.now();
    count = now;
  }
}

/**
 * The Git commands that the daemon runs because of `operation`. Not the question for Git's version, which each daemon
 * asks once, when it first needs to know.
 */
export async function gitCallsDuring(
  daemon: TestDaemon,
  operation: () => unknown,
  quietMs?: number,
  timeoutMs?: number,
): Promise<GitCall[]> {
  const before = daemon.gitCalls().length;
  await operation();
  await gitIsQuiet(daemon, quietMs, timeoutMs);
  return daemon.gitCalls().slice(before).filter((call) => gitOperation(call) !== "--version");
}

/** The folders of these commands, each one once. */
export function gitFolders(calls: GitCall[]): Set<string> {
  return new Set(calls.map((call) => call.folder));
}
