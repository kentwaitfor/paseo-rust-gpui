/** What the programs share that measure the original desktop app and the port's. */
import { execFile } from "node:child_process";
import { readFileSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import type { Page } from "playwright";
import { percentile, round } from "./speed-parts.ts";
import type { World } from "./world.ts";

export const QUIET_MS = 5_000;
export const WORDS = 1_500;
export const WORD_EVERY_MS = 5;
const LONG_REPLY = Array.from({ length: WORDS }, (_, at) => `word${at}${at % 60 === 59 ? "\n\n" : ""}`).join(" ");

/** What a person types into the message box. */
export const TYPED = "A few words about what the agent does next";

export type Sample = Record<string, number>;

/** Processor time, and memory of which shared memory counts once. On a Mac it is what Activity Monitor shows. */
export async function usage(root: number): Promise<{ memoryMb: number; cpuMs: number; processes: number }> {
  return process.platform === "linux" ? usageOnLinux(root) : usageOnMac(root);
}

/** Pages that several processes share are divided among them. */
async function usageOnLinux(root: number): Promise<{ memoryMb: number; cpuMs: number; processes: number }> {
  const { stdout } = await promisify(execFile)("ps", ["-axo", "pid=,ppid=,cputimes="]);
  const own = treeOf(root, rowsOf(stdout));
  const memoryKb = own.map(([pid]) => Number(readFileSync(`/proc/${pid}/smaps_rollup`, "utf8").match(/^Pss:\s+(\d+)/m)?.[1]));
  // `ps` only has whole seconds.
  const ticks = own.map(([pid]) => {
    const fields = readFileSync(`/proc/${pid}/stat`, "utf8").split(") ")[1]!.split(" ");
    return Number(fields[11]) + Number(fields[12]);
  });
  const sum = (all: number[]) => all.reduce((one, other) => one + other, 0);
  return { memoryMb: sum(memoryKb) / 1024, cpuMs: sum(ticks) * 10, processes: own.length };
}

type Row = [pid: string, parent: string, time: string];

const rowsOf = (ps: string): Row[] => ps.trim().split("\n").map((line) => line.trim().split(/\s+/) as Row);

/** The process and all that it started. */
function treeOf(root: number, rows: Row[]): Row[] {
  const tree = new Set([String(root)]);
  for (let size = 0; size !== tree.size; ) {
    size = tree.size;
    for (const [pid, parent] of rows) if (tree.has(parent)) tree.add(pid);
  }
  return rows.filter(([pid]) => tree.has(pid));
}

async function usageOnMac(root: number): Promise<{ memoryMb: number; cpuMs: number; processes: number }> {
  const run = promisify(execFile);
  const [{ stdout: ps }, { stdout: top }] = await Promise.all([
    run("ps", ["-axo", "pid=,ppid=,time="]),
    run("top", ["-l", "1", "-stats", "pid,mem"], { maxBuffer: 2 ** 24 }),
  ]);
  const own = treeOf(root, rowsOf(ps));
  const pids = new Set(own.map(([pid]) => pid));
  let memoryMb = 0;
  let found = 0;
  for (const [, pid = "", size, unit] of top.matchAll(/^(\d+)\*?\s+(\d+)([KMGB])/gm)) {
    if (!pids.has(pid)) continue;
    found += 1;
    memoryMb += Number(size) * ({ B: 2 ** -20, K: 2 ** -10, M: 1, G: 2 ** 10 }[unit as "B" | "K" | "M" | "G"]);
  }
  if (found === 0) throw new Error("The app's memory could not be read");
  const seconds = (time: string) => time.split(":").reduce((all, part) => all * 60 + Number(part), 0);
  const cpuMs = own.reduce((sum, [, , time]) => sum + seconds(time) * 1000, 0);
  return { memoryMb, cpuMs, processes: found };
}

export async function createAgent(client: DaemonClient, world: World, workspaceId: string, title = "Speed agent"): Promise<string> {
  const { id } = await client.createAgent({
    provider: "mock",
    cwd: world.repo,
    workspaceId,
    title,
    modeId: "load-test",
    model: "e2e-fast-stream",
    providerOptions: { mockStreamingAssistantResponse: LONG_REPLY, mockStreamingAssistantIntervalMs: WORD_EVERY_MS },
  });
  return id;
}

export type Summary = Record<string, { median: number; min: number; max: number }>;

export function summaryOf(samples: Sample[]): Summary {
  return Object.fromEntries(
    Object.keys(samples[0] ?? {}).map((name) => {
      const all = samples.map((sample) => sample[name] ?? Number.NaN);
      return [name, { median: round(percentile(all, 0.5)), min: round(Math.min(...all)), max: round(Math.max(...all)) }];
    }),
  );
}

/** From the moments when frames began. */
export function gapsOf(frames: number[]): Sample {
  const gaps = frames.slice(1).map((time, at) => time - (frames[at] as number));
  return {
    frames: gaps.length,
    frameP50Ms: percentile(gaps, 0.5),
    frameP95Ms: percentile(gaps, 0.95),
    frameWorstMs: Math.max(...gaps),
  };
}

export type Frame = [began: number, drawn: number];

/** How long the app itself worked on each frame. A computer without a graphics card draws in it as well. */
export const drawingOf = (frames: Frame[]): Sample => {
  const took = frames.map(([began, drawn]) => drawn - began);
  return { drawP50Ms: percentile(took, 0.5), drawP95Ms: percentile(took, 0.95), drawWorstMs: Math.max(...took) };
};

/** How long letters took from the key until they were drawn. */
export const typingOf = (took: number[]): Sample => ({
  letterP50Ms: percentile(took, 0.5),
  letterP95Ms: percentile(took, 0.95),
  letterWorstMs: Math.max(...took),
});

/** How long letters take in the message box, from the key until the page has drawn them. */
export async function typeInPage(page: Page): Promise<Sample> {
  await page.getByRole("textbox", { name: "Message agent..." }).filter({ visible: true }).first().click();
  await page.evaluate(() => {
    const took: number[] = [];
    Object.assign(window, { speedLetters: took });
    const drawn = new MessageChannel();
    const pressed: number[] = [];
    drawn.port1.onmessage = () => took.push(performance.now() - (pressed.shift() as number));
    const hear = (event: KeyboardEvent): void => {
      pressed.push(event.timeStamp);
      // A frame runs this before it is drawn, and the message comes after that.
      requestAnimationFrame(() => drawn.port2.postMessage(null));
    };
    window.addEventListener("keydown", hear, { capture: true });
  });
  await page.keyboard.type(TYPED, { delay: 80 });
  await delay(500);
  const took = await page.evaluate(() => (window as unknown as { speedLetters: number[] }).speedLetters);
  if (took.length !== TYPED.length) throw new Error(`${took.length} of ${TYPED.length} letters were drawn`);
  return typingOf(took);
}
