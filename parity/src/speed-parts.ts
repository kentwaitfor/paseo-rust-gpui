/** What the programs that measure daemons share. */
import { copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon, type DaemonProgram } from "./daemon.ts";
import type { Meter } from "./usage.ts";

const STOP_MS = 10_000;

export function percentile(values: number[], share: number): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? Number.NaN;
}

export const round = (value: number): number => Math.round(value * 100) / 100;

export async function save(file: string, content: unknown): Promise<void> {
  await mkdir(path.dirname(file), { recursive: true });
  await writeFile(file, `${JSON.stringify(content, null, 1)}\n`);
}

export function machine() {
  return {
    processor: os.cpus()[0]?.model,
    cores: os.cpus().length,
    memoryGb: os.totalmem() / 2 ** 30,
    system: `${os.platform()} ${os.release()} ${os.arch()}`,
    node: process.version,
    loadBefore: round(os.loadavg()[0] ?? 0),
  };
}

/**
 * The original daemon with a copy of Node. Two processes of one program share its pages, and sharing
 * them with this program would make the daemon look smaller.
 */
export async function separateOriginal(): Promise<{ original: DaemonProgram; remove: () => Promise<void> }> {
  const folder = await mkdtemp(path.join(os.tmpdir(), "paseo-speed-"));
  const command = path.join(folder, "node");
  await copyFile(process.execPath, command);
  return {
    original: { ...originalDaemon(), command },
    remove: () => rm(folder, { recursive: true, force: true }),
  };
}

/** Asks the daemon to stop, and counts what is left of it 10 s later. */
export async function stopDaemon(pid: number, meter: Meter): Promise<{ stopMs: number; processesLeft?: number }> {
  const from = performance.now();
  process.kill(pid, "SIGTERM");
  let stopMs = STOP_MS;
  while (performance.now() - from < STOP_MS) {
    await delay(10);
    if (stopMs === STOP_MS && !isRunning(pid)) stopMs = performance.now() - from;
  }
  const left = meter.running();
  if (left === null) return { stopMs };
  for (const command of left) console.log(`Still running after the stop: ${command}`);
  return { stopMs, processesLeft: left.length };
}

function isRunning(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}
