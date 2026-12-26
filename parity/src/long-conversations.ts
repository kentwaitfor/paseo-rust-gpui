/**
 * Measures how a daemon copes with a long conversation, in turn with the original.
 *
 *   npm run conversation-data -- --rows 10000 --out <data>
 *   npm run long-conversations -- --data <data> --daemon <program> --pairs 5 --out <file>
 *
 *   --before-start and --cores work as in speed.ts
 *   --quiet <seconds>   how long the daemon is left alone after the start, 60 by default
 *   --after <seconds>   and after the conversation was closed, 120 by default
 *
 * A step may take five minutes. A run ends early after that, or when the connection broke three times. Both
 * are results, so such a run is kept.
 */
import { execFile } from "node:child_process";
import { access, constants, cp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs, promisify } from "node:util";
import { getHeapStatistics } from "node:v8";
import { Worker } from "node:worker_threads";
import { type Conversation, describedIn, LABEL } from "./conversation-data.ts";
import type { Order, Reading, Step } from "./conversation-reader.ts";
import { Daemon, type DaemonProgram } from "./daemon.ts";
import { sandboxed } from "./sandbox.ts";
import { machine, save, separateOriginal, stopDaemon } from "./speed-parts.ts";
import { createMeter, type Meter } from "./usage.ts";
import { createClient, worldFolder } from "./world.ts";

const STEP_LIMIT_MS = 300_000;
const BREAKS = 3;
const PULSE_EVERY_MS = 1_000;
/** Lines of the daemon's log that say how a worker ended or what went wrong. Paseo's level 50 is an error. */
const TELLING = /worker (crashed|exited|ended)|starting a new worker|fatal|out of memory|panicked|allocation|"level":(50|60|"error")/i;
const LINES_KEPT = 40;

interface Settings {
  quietMs: number;
  afterMs: number;
  beforeStart?: string;
  cores?: string;
}

/** What one step cost, and what came of it. */
interface StepResult extends Partial<Reading> {
  step: Step | "start" | "quiet" | "after";
  ms: number;
  cpuMs: number;
  highestAnonymousMb: number | null;
  /** How long a small request took that was sent each second beside the step. */
  pulse?: Pulse;
}

interface Pulse {
  sent: number;
  failed: number;
  medianMs: number;
  /** A request that is still open at the end counts with the time it has waited. */
  longestMs: number;
}

interface Result {
  steps: StepResult[];
  idleMemoryMb?: number;
  memoryAfterwardsMb?: number;
  processes?: number;
  outcome: "finished" | "time" | "breaks" | "failed";
  /** Why, if it failed in a way that no step expects. */
  error?: string;
  workerStarts: number;
  /** Processes that the system ended because the machine had no memory left. */
  outOfMemory: number | null;
  stopMs?: number;
  processesLeft?: number;
  log: string[];
}

/** Asks the daemon for its list of agents each second, over a connection of its own. */
function startPulse(url: string): () => Pulse {
  const times: number[] = [];
  let failed = 0;
  let sent = 0;
  let openSince: number | null = null;
  let isOver = false;
  const beat = async () => {
    let client: ReturnType<typeof createClient> | null = null;
    while (!isOver) {
      const from = performance.now();
      sent += 1;
      openSince = from;
      try {
        if (!client) {
          client = createClient(url, { clientId: "parity-pulse" });
          await client.connect();
        }
        await client.fetchAgents({ timeout: STEP_LIMIT_MS });
        times.push(performance.now() - from);
      } catch {
        if (!isOver) failed += 1;
        await client?.close().catch(() => undefined);
        client = null;
      }
      openSince = null;
      await delay(Math.max(0, from + PULSE_EVERY_MS - performance.now()));
    }
    await client?.close().catch(() => undefined);
  };
  void beat();
  return () => {
    isOver = true;
    const all = openSince === null ? times : [...times, performance.now() - openSince];
    all.sort((a, b) => a - b);
    return { sent, failed, medianMs: all[Math.floor(all.length / 2)] ?? 0, longestMs: all.at(-1) ?? 0 };
  };
}

class Reader {
  readonly #worker: Worker;

  constructor(url: string, agentId: string) {
    this.#worker = new Worker(new URL("./conversation-reader.ts", import.meta.url), { workerData: { url, agentId } });
  }

  carryOut(order: Order): Promise<Reading> {
    return new Promise((resolve, reject) => {
      const settle = (work: () => void) => {
        this.#worker.off("message", hear).off("error", fail);
        work();
      };
      const fail = (error: Error) => settle(() => reject(error));
      const hear = (answer: { reading: Reading } | { failure: string }) =>
        settle(() => ("reading" in answer ? resolve(answer.reading) : reject(new Error(answer.failure))));
      this.#worker.on("message", hear).on("error", fail);
      this.#worker.postMessage(order);
    });
  }

  async end(): Promise<void> {
    await this.#worker.terminate();
  }
}

async function measure(
  program: DaemonProgram,
  data: string,
  about: Conversation,
  label: string,
  settings: Settings,
): Promise<Result> {
  const root = await worldFolder(LABEL);
  const logFile = path.join(root, "measured.log");
  const meter = createMeter(program, `long-${process.pid}-${label}`, settings.cores);
  const result: Result = { steps: [], outcome: "finished", workerStarts: 0, outOfMemory: null, log: [] };
  let daemon: Daemon | null = null;
  let reader: Reader | null = null;

  /** Measures one part of the run. */
  const during = async (step: StepResult["step"], work: () => Promise<Partial<Reading>>, url?: string) => {
    const before = (await meter.usage(daemon?.pid ?? null)).cpuMs;
    const peak = meter.watchPeak();
    const pulse = url ? startPulse(url) : null;
    const from = performance.now();
    let outcome: Partial<Reading> = {};
    try {
      outcome = await work();
    } finally {
      const ms = performance.now() - from;
      const beats = pulse?.();
      const highestAnonymousMb = peak();
      const cpuMs = (await meter.usage(daemon?.pid ?? null)).cpuMs - before;
      result.steps.push({ step, ms, cpuMs, highestAnonymousMb, ...(beats ? { pulse: beats } : {}), ...outcome });
    }
    return outcome;
  };

  try {
    await rm(root, { recursive: true, force: true });
    await cp(path.join(data, "world"), root, { recursive: true, preserveTimestamps: true });
    if (settings.beforeStart) await promisify(execFile)(settings.beforeStart);
    await during("start", async () => {
      const userHome = path.join(root, "home");
      daemon = await Daemon.start(sandboxed(meter.program), { userHome, logFile, startLimitMs: STEP_LIMIT_MS });
      return {};
    });
    if (!daemon) throw new Error("The daemon did not start");
    const { pid, url } = daemon as Daemon;
    await during("quiet", async () => {
      await delay(settings.quietMs);
      return {};
    });
    const idle = await meter.usage(pid);
    result.idleMemoryMb = idle.memoryMb;
    result.processes = idle.processes;
    reader = new Reader(url, about.agentId);
    let breaksLeft = BREAKS;
    for (const step of ["open", "older", "reopen"] as const) {
      const active = reader;
      const reading = await during(step, () => active.carryOut({ step, limitMs: STEP_LIMIT_MS, breaksLeft }), url);
      breaksLeft -= reading.breaks ?? 0;
      if (!reading.ended) continue;
      result.outcome = reading.ended;
      break;
    }
    if (result.outcome === "finished") {
      await reader.carryOut({ step: "close", limitMs: STEP_LIMIT_MS, breaksLeft: 1 });
      await during("after", async () => {
        await delay(settings.afterMs);
        return {};
      });
    }
    result.memoryAfterwardsMb = (await meter.usage(pid)).memoryMb;
  } catch (error) {
    result.outcome = "failed";
    result.error = String(error);
  } finally {
    await reader?.end();
    await finish(result, daemon, meter, logFile);
    await meter.close();
    await rm(root, { recursive: true, force: true });
  }
  return result;
}

async function finish(result: Result, daemon: Daemon | null, meter: Meter, logFile: string): Promise<void> {
  if (daemon) {
    const stopped = await stopDaemon(daemon.pid, meter).catch(() => ({}));
    Object.assign(result, stopped);
    await daemon.stop().catch(() => undefined);
  }
  result.outOfMemory = meter.outOfMemory();
  const log = (await readFile(logFile, "utf8").catch(() => "")).split("\n");
  result.workerStarts = log.filter((line) => /Restarting worker|Starting a new worker/.test(line)).length;
  result.log = log.filter((line) => TELLING.test(line)).slice(0, LINES_KEPT).map((line) => line.slice(0, 700));
}

const { values } = parseArgs({
  options: {
    data: { type: "string" },
    daemon: { type: "string" },
    pairs: { type: "string", default: "5" },
    out: { type: "string" },
    quiet: { type: "string", default: "60" },
    after: { type: "string", default: "120" },
    "before-start": { type: "string" },
    cores: { type: "string" },
  },
});
const pairs = Number(values.pairs);
const settings: Settings = {
  quietMs: Number(values.quiet) * 1000,
  afterMs: Number(values.after) * 1000,
  ...(values["before-start"] ? { beforeStart: path.resolve(values["before-start"]) } : {}),
  ...(values.cores ? { cores: values.cores } : {}),
};
if (!(settings.quietMs >= 0 && settings.afterMs >= 0)) throw new Error("--quiet and --after take a number of seconds");
if (!Number.isInteger(pairs) || pairs < 1) throw new Error("--pairs takes a whole number from 1");
if (!values.data || !values.daemon || !values.out) throw new Error("--data, --daemon and --out are needed");
await access(values.daemon, constants.X_OK);
const data = path.resolve(values.data);
const out = path.resolve(values.out);
const about = JSON.parse(await readFile(describedIn(data), "utf8")) as Conversation;

const { original, remove } = await separateOriginal();
const programs = {
  first: original,
  second: { name: values.daemon, command: path.resolve(values.daemon), args: [], cwd: os.tmpdir() },
};
const header = {
  first: original.name,
  second: programs.second.name,
  machine: { ...machine(), nodeHeapLimitMb: getHeapStatistics().heap_size_limit / 2 ** 20 },
  conversation: about,
  settings: { pairs, STEP_LIMIT_MS, BREAKS, PULSE_EVERY_MS, ...settings },
};
const runs: ({ pair: number; side: keyof typeof programs; from: string; to: string } & Result)[] = [];
try {
  for (let pair = 1; pair <= pairs; pair++) {
    for (const side of pair % 2 === 1 ? (["first", "second"] as const) : (["second", "first"] as const)) {
      const from = new Date().toISOString();
      const result = await measure(programs[side], data, about, `${about.rows}-${pair}-${side}`, settings);
      runs.push({ pair, side, from, to: new Date().toISOString(), ...result });
      // Saved each time, so that an interruption loses one run at most.
      await save(out, { ...header, runs });
      const pages = result.steps.map(({ step, pages, refusals }) =>
        pages ? `${step} ${pages.length} pages${refusals?.length ? `, ${refusals.length} refused` : ""}` : "",
      );
      const how = [result.outcome, result.error, `${result.workerStarts} new workers`, ...pages].filter(Boolean);
      console.log(`${about.rows} rows, pair ${pair} of ${pairs}, ${side}: ${how.join("; ")}`);
    }
  }
} finally {
  await remove();
}
