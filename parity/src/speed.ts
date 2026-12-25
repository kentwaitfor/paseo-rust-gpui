/**
 * Measures start time, reply time, streaming, terminal output and memory of a daemon.
 *
 *   npm run speed                             the original, saved in speed/
 *   npm run speed -- --daemon <program>       another daemon, only printed
 *   npm run speed -- --pairs 10 --daemon <program> --out <file>
 *                                             the original and the other one in turn
 *   npm run speed -- --pairs 10 --out <file>  the original against itself, which shows the noise
 *
 *   --skip-terminal           for a daemon that has no terminals. Leaves them out on both sides
 *   --quiet <seconds>         how long the daemon is left alone before its memory is read
 *   --before-start <program>  runs before each measured start, to empty caches or wait for a quiet machine
 *   --cores <list>            keeps the daemon on these cores, as in 4-7. Linux only
 *
 * Numbers can only be compared when both were taken on the same idle machine.
 */
import { execFile } from "node:child_process";
import { access, constants, copyFile, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs, promisify } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { captureFolder, type DaemonProgram, originalDaemon } from "./daemon.ts";
import { createMeter, type Meter, type Usage } from "./usage.ts";
import { World } from "./world.ts";

const REPEATS = 7;
const REQUESTS = 300;
const TURNS = 20;
const AGENTS = 8;
const WORDS = 1_500;
const WORD_EVERY_MS = 5;
const TERMINAL_LINES = 200_000;
const SHORT_REPLY = "Hello there";
const STOP_MS = 10_000;

const LONG_REPLY = Array.from({ length: WORDS }, (_, at) => `word${at}`).join(" ");

type Sample = Record<string, number>;

/** One daemon of a pair, with when it was measured. */
interface Run {
  pair: number;
  side: "first" | "second";
  from: string;
  to: string;
  sample?: Sample;
  error?: string;
}

interface Settings {
  quietMs: number;
  terminal: boolean;
  beforeStart?: string;
  cores?: string;
}

function percentile(values: number[], share: number): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? Number.NaN;
}

async function createAgent(client: DaemonClient, world: World, workspaceId: string, reply: string) {
  const agent = await client.createAgent({
    provider: "mock",
    cwd: world.repo,
    workspaceId,
    title: "Speed agent",
    modeId: "load-test",
    model: "e2e-fast-stream",
    providerOptions: { mockStreamingAssistantResponse: reply, mockStreamingAssistantIntervalMs: WORD_EVERY_MS },
  });
  await client.observeTimeline([agent.id]).ready;
  return agent.id;
}

async function requestTimes(client: DaemonClient): Promise<number[]> {
  const times: number[] = [];
  for (let at = 0; at < REQUESTS; at++) {
    const from = performance.now();
    await client.fetchWorkspaces();
    times.push(performance.now() - from);
  }
  return times;
}

/** From sending a message to the first piece of the answer. */
async function firstTextTimes(client: DaemonClient, agentId: string): Promise<number[]> {
  const times: number[] = [];
  for (let turn = 0; turn < TURNS; turn++) {
    const arrived = Promise.withResolvers<number>();
    let reply = "";
    const stop = onText(client, (_, text) => {
      reply += text;
      arrived.resolve(performance.now());
    });
    const from = performance.now();
    await client.sendMessage(agentId, "Say hello");
    const first = await Promise.race([arrived.promise, delay(20_000, null, { ref: false })]);
    if (first === null) throw new Error("No answer came within 20 s");
    times.push(first - from);
    await client.waitForFinish(agentId, 20_000);
    stop();
    if (reply !== SHORT_REPLY) throw new Error(`Short answer incomplete: ${reply}`);
  }
  return times;
}

function onText(client: DaemonClient, handle: (agentId: string, text: string) => void): () => void {
  return client.subscribeRawMessages((message: any) => {
    const item = message.type === "agent_stream" ? message.payload.event.item : undefined;
    if (item?.type === "assistant_message") handle(message.payload.agentId, item.text);
  });
}

/** Several agents answer at once. Gaps are between pieces of one agent's answer. */
async function streamTogether(
  client: DaemonClient,
  agentIds: string[],
  usage: () => Promise<Usage>,
): Promise<Sample> {
  const last = new Map<string, number>();
  const lengths = new Map<string, number>();
  const gaps: number[] = [];
  const stop = onText(client, (agentId, text) => {
    const now = performance.now();
    const before = last.get(agentId);
    if (before !== undefined) gaps.push(now - before);
    last.set(agentId, now);
    lengths.set(agentId, (lengths.get(agentId) ?? 0) + text.length);
  });
  const before = await usage();
  const from = performance.now();
  await Promise.all(agentIds.map((id) => client.sendMessage(id, "Write a lot")));
  await Promise.all(agentIds.map((id) => client.waitForFinish(id, 120_000)));
  const took = performance.now() - from;
  const after = await usage();
  stop();
  for (const id of agentIds) {
    if (lengths.get(id) !== LONG_REPLY.length) throw new Error(`Agent text incomplete: ${lengths.get(id)}`);
  }
  return {
    streamTotalMs: took,
    streamGapP50Ms: percentile(gaps, 0.5),
    streamGapP95Ms: percentile(gaps, 0.95),
    streamCpuMs: after.cpuMs - before.cpuMs,
    memoryAfterStreamMb: after.memoryMb,
  };
}

async function terminalOutput(client: DaemonClient, world: World, workspaceId: string): Promise<Sample> {
  const terminal = (await client.createTerminal(world.repo, "speed", undefined, { workspaceId })).terminal;
  if (!terminal) throw new Error("No terminal was created");
  await client.subscribeTerminal(terminal.id, {
    restore: { mode: "visible-snapshot", scrollbackLines: 200, size: { rows: 24, cols: 80 } },
  });
  await delay(500);
  const done = Promise.withResolvers<number>();
  let tail = "";
  let bytes = 0;
  const stop = client.onTerminalStreamEvent((event) => {
    if (event.type !== "output") return;
    bytes += event.data.length;
    tail = (tail + Buffer.from(event.data).toString("latin1")).slice(-200);
    if (tail.includes("speed-2")) done.resolve(performance.now());
  });
  const from = performance.now();
  client.sendTerminalInput(terminal.id, {
    type: "input",
    data: `seq 1 ${TERMINAL_LINES}; echo speed-$((1+1))\r`,
  });
  const finished = await Promise.race([done.promise, delay(60_000, null, { ref: false })]);
  stop();
  if (finished === null) throw new Error("The terminal output never ended");
  await client.killTerminal(terminal.id);
  return { terminalMs: finished - from, terminalMbReceived: bytes / 2 ** 20 };
}

/** Asks the daemon to stop, and counts what is left of it 10 s later. */
async function stopDaemon(world: World, meter: Meter): Promise<Sample> {
  const from = performance.now();
  process.kill(world.daemon.pid, "SIGTERM");
  let stopMs = STOP_MS;
  while (performance.now() - from < STOP_MS) {
    await delay(10);
    if (stopMs === STOP_MS && !isRunning(world.daemon.pid)) stopMs = performance.now() - from;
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

async function measure(original: DaemonProgram, label: string, settings: Settings): Promise<Sample> {
  const meter = createMeter(original, `speed-${process.pid}-${label}`, settings.cores);
  let world: World | null = null;
  let peak: (() => number | null) | null = null;
  try {
    // World.create also makes a git repository, so the start is timed on a restart with an existing home.
    world = await World.create(meter.program, `speed/${label}`);
    await world.daemon.stop();
    const left = meter.running();
    if (left?.length) console.log(`Ended before the measured start: ${left.join(", ")}`);
    await meter.endAll();
    if (settings.beforeStart) await promisify(execFile)(settings.beforeStart);
    const unused = await meter.usage(0);
    peak = meter.watchPeak();
    const from = performance.now();
    await world.daemon.restart();
    const startMs = performance.now() - from;
    const { pid } = world.daemon;
    const usage = () => meter.usage(pid);
    // Straight to the daemon: the recorder would add its own time.
    const client = world.client({}, world.daemon.url);
    await client.connect();
    await client.fetchAgents({ subscribe: {} });
    const workspaceId = (await client.openProject(world.repo)).workspace?.id;
    if (!workspaceId) throw new Error("No workspace was opened");
    const started = await usage();
    await delay(settings.quietMs);
    const idle = await usage();
    const requests = await requestTimes(client);
    const short = await createAgent(client, world, workspaceId, SHORT_REPLY);
    const first = await firstTextTimes(client, short);
    const agents: string[] = [];
    for (let at = 0; at < AGENTS; at++) agents.push(await createAgent(client, world, workspaceId, LONG_REPLY));
    const stream = await streamTogether(client, agents, usage);
    const terminal = settings.terminal ? await terminalOutput(client, world, workspaceId) : {};
    const busy = await usage();
    await delay(settings.quietMs);
    const settled = await usage();
    const highest = peak();
    return {
      startMs,
      startCpuMs: started.cpuMs - unused.cpuMs,
      idleMemoryMb: idle.memoryMb,
      idleProcesses: idle.processes,
      idleCpuMs: idle.cpuMs - started.cpuMs,
      requestP50Ms: percentile(requests, 0.5),
      requestP95Ms: percentile(requests, 0.95),
      firstTextP50Ms: percentile(first, 0.5),
      firstTextP95Ms: percentile(first, 0.95),
      ...stream,
      ...terminal,
      memoryAfterwardsMb: settled.memoryMb,
      idleAfterwardsCpuMs: settled.cpuMs - busy.cpuMs,
      totalCpuMs: settled.cpuMs - unused.cpuMs,
      ...(highest === null ? {} : { highestAnonymousMb: highest }),
      ...(await stopDaemon(world, meter)),
    };
  } finally {
    peak?.();
    try {
      await world?.dispose();
    } finally {
      await meter.close();
    }
  }
}

const round = (value: number): number => Math.round(value * 100) / 100;

function summarize(samples: Sample[]) {
  return Object.fromEntries(
    Object.keys(samples[0] ?? {}).map((name) => {
      const all = samples.map((sample) => sample[name] ?? Number.NaN);
      const [median, min, max] = [percentile(all, 0.5), Math.min(...all), Math.max(...all)].map(round);
      return [name, { median, min, max }];
    }),
  );
}

async function save(file: string, content: unknown): Promise<void> {
  await mkdir(path.dirname(file), { recursive: true });
  await writeFile(file, `${JSON.stringify(content, null, 1)}\n`);
}

const { values } = parseArgs({
  options: {
    daemon: { type: "string" },
    pairs: { type: "string" },
    out: { type: "string" },
    "skip-terminal": { type: "boolean", default: false },
    quiet: { type: "string", default: "5" },
    "before-start": { type: "string" },
    cores: { type: "string" },
  },
});
const settings: Settings = {
  quietMs: Number(values.quiet) * 1000,
  terminal: !values["skip-terminal"],
  ...(values["before-start"] ? { beforeStart: path.resolve(values["before-start"]) } : {}),
  ...(values.cores ? { cores: values.cores } : {}),
};
const pairs = Number(values.pairs ?? 0);
if (!(settings.quietMs >= 0)) throw new Error("--quiet takes a number of seconds");
if (!Number.isInteger(pairs) || pairs < 0) throw new Error("--pairs takes a whole number");
if (pairs > 0 && !values.out) throw new Error("--pairs needs --out");
if (values.daemon) await access(values.daemon, constants.X_OK);

// Two processes of one program share its pages. With a copy, the original daemon shares none with this
// program, which would make the daemon look smaller.
const copies = await mkdtemp(path.join(os.tmpdir(), "paseo-speed-"));
const ownNode = path.join(copies, "node");
await copyFile(process.execPath, ownNode);
const original = { ...originalDaemon(), command: ownNode };
const other = values.daemon
  ? { name: values.daemon, command: path.resolve(values.daemon), args: [], cwd: process.cwd() }
  : original;

const header = {
  machine: {
    processor: os.cpus()[0]?.model,
    cores: os.cpus().length,
    memoryGb: os.totalmem() / 2 ** 30,
    system: `${os.platform()} ${os.release()} ${os.arch()}`,
    node: process.version,
    loadBefore: round(os.loadavg()[0] ?? 0),
  },
  settings: {
    REPEATS: pairs || REPEATS,
    REQUESTS,
    TURNS,
    AGENTS,
    WORDS,
    WORD_EVERY_MS,
    ...(settings.terminal ? { TERMINAL_LINES } : {}),
    ...settings,
  },
};

try {
  if (pairs > 0) await measurePairs(path.resolve(values.out ?? ""));
  else await measureOne();
} finally {
  await rm(copies, { recursive: true, force: true });
}

async function measureOne(): Promise<void> {
  const samples: Sample[] = [];
  for (let repeat = 1; repeat <= REPEATS; repeat++) {
    samples.push(await measure(other, String(repeat), settings));
    console.log(`Repeat ${repeat} of ${REPEATS} done`);
  }
  const summary = summarize(samples);
  console.table(summary);
  const own = path.join(captureFolder(), "..", "..", "speed", `${path.basename(captureFolder())}.json`);
  const file = values.out ?? (values.daemon ? undefined : own);
  if (file) await save(file, { daemon: other.name, ...header, summary, samples });
}

/** The first and second program take turns in going first. A failed run is a result too, so it is kept. */
async function measurePairs(file: string): Promise<void> {
  const programs = { first: original, second: other };
  const runs: Run[] = [];
  for (let pair = 1; pair <= pairs; pair++) {
    for (const side of pair % 2 === 1 ? (["first", "second"] as const) : (["second", "first"] as const)) {
      const from = new Date().toISOString();
      const outcome = await measure(programs[side], `${pair}-${side}`, settings).then(
        (sample) => ({ sample }),
        (error: unknown) => ({ error: String(error) }),
      );
      runs.push({ pair, side, from, to: new Date().toISOString(), ...outcome });
      // Saved each time, so that an interruption loses one run at most.
      await save(file, { first: original.name, second: other.name, ...header, runs });
      console.log(`Pair ${pair} of ${pairs}, ${side}: ${"error" in outcome ? outcome.error : "done"}`);
    }
  }
  for (const side of ["first", "second"] as const) {
    console.log(`${side}: ${programs[side].name}`);
    console.table(summarize(runs.flatMap((run) => (run.side === side && run.sample ? [run.sample] : []))));
  }
}
