/**
 * Measures start time, reply time, streaming, terminal output and memory of a daemon.
 *
 *   npm run speed                             the original, saved in speed/
 *   npm run speed -- --daemon <program>       another daemon, only printed
 *
 * Numbers can only be compared when both were taken on the same idle machine.
 */
import { execFile } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs, promisify } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { captureFolder, type DaemonProgram, originalDaemon } from "./daemon.ts";
import { World } from "./world.ts";

const REPEATS = 7;
const REQUESTS = 300;
const TURNS = 20;
const AGENTS = 8;
const WORDS = 1_500;
const WORD_EVERY_MS = 5;
const TERMINAL_LINES = 200_000;
const QUIET_MS = 5_000;

const LONG_REPLY = Array.from({ length: WORDS }, (_, at) => `word${at}`).join(" ");

type Sample = Record<string, number>;

interface Usage {
  memoryMb: number;
  cpuMs: number;
  processes: number;
}

/** Resident memory and processor time of the daemon and everything below it. */
async function usage(root: number): Promise<Usage> {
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
    cpuMs: mine.reduce((sum, [, , , time]) => sum + cpuMs(time), 0),
    processes: mine.length,
  };
}

/** Reads [[days-]hours:]minutes:seconds[.fraction]. */
function cpuMs(time: string): number {
  const [clock = "0", days = "0"] = time.split("-").reverse();
  return (Number(days) * 86_400 + clock.split(":").reduce((sum, part) => sum * 60 + Number(part), 0)) * 1000;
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
    const stop = onText(client, () => arrived.resolve(performance.now()));
    const from = performance.now();
    await client.sendMessage(agentId, "Say hello");
    times.push((await arrived.promise) - from);
    stop();
    await client.waitForFinish(agentId, 20_000);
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
async function streamTogether(client: DaemonClient, agentIds: string[], pid: number): Promise<Sample> {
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
  const before = await usage(pid);
  const from = performance.now();
  await Promise.all(agentIds.map((id) => client.sendMessage(id, "Write a lot")));
  await Promise.all(agentIds.map((id) => client.waitForFinish(id, 120_000)));
  const took = performance.now() - from;
  const after = await usage(pid);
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

async function measure(program: DaemonProgram, repeat: number): Promise<Sample> {
  // World.create also makes a git repository, so the start is timed on a restart with an existing home.
  const world = await World.create(program, `speed/${repeat}`);
  try {
    await world.daemon.stop();
    const from = performance.now();
    await world.daemon.restart();
    const startMs = performance.now() - from;
    const { pid } = world.daemon;
    // Straight to the daemon: the recorder would add its own time.
    const client = world.client({}, world.daemon.url);
    await client.connect();
    await client.fetchAgents({ subscribe: {} });
    const workspaceId = (await client.openProject(world.repo)).workspace?.id;
    if (!workspaceId) throw new Error("No workspace was opened");
    await delay(QUIET_MS);
    const idle = await usage(pid);
    const requests = await requestTimes(client);
    const short = await createAgent(client, world, workspaceId, "Hello there");
    const first = await firstTextTimes(client, short);
    const agents: string[] = [];
    for (let at = 0; at < AGENTS; at++) agents.push(await createAgent(client, world, workspaceId, LONG_REPLY));
    const stream = await streamTogether(client, agents, pid);
    const terminal = await terminalOutput(client, world, workspaceId);
    await delay(QUIET_MS);
    const settled = await usage(pid);
    return {
      startMs,
      idleMemoryMb: idle.memoryMb,
      idleProcesses: idle.processes,
      requestP50Ms: percentile(requests, 0.5),
      requestP95Ms: percentile(requests, 0.95),
      firstTextP50Ms: percentile(first, 0.5),
      firstTextP95Ms: percentile(first, 0.95),
      ...stream,
      ...terminal,
      memoryAfterwardsMb: settled.memoryMb,
    };
  } finally {
    await world.dispose();
  }
}

const { values } = parseArgs({ options: { daemon: { type: "string" } } });
const program = values.daemon
  ? { name: values.daemon, command: path.resolve(values.daemon), args: [], cwd: process.cwd() }
  : originalDaemon();
const loadBefore = os.loadavg()[0] ?? 0;
const samples: Sample[] = [];
for (let repeat = 1; repeat <= REPEATS; repeat++) {
  samples.push(await measure(program, repeat));
  console.log(`Repeat ${repeat} of ${REPEATS} done`);
}
const round = (value: number): number => Math.round(value * 100) / 100;
const summary = Object.fromEntries(
  Object.keys(samples[0] ?? {}).map((name) => {
    const all = samples.map((sample) => sample[name] ?? Number.NaN);
    return [name, { median: round(percentile(all, 0.5)), min: round(Math.min(...all)), max: round(Math.max(...all)) }];
  }),
);
console.table(summary);
if (!values.daemon) {
  const machine = {
    processor: os.cpus()[0]?.model,
    cores: os.cpus().length,
    memoryGb: os.totalmem() / 2 ** 30,
    system: `${os.platform()} ${os.release()} ${os.arch()}`,
    node: process.version,
    loadBefore: round(loadBefore),
  };
  const settings = { REPEATS, REQUESTS, TURNS, AGENTS, WORDS, WORD_EVERY_MS, TERMINAL_LINES };
  const file = path.join(captureFolder(), "..", "..", "speed", `${path.basename(captureFolder())}.json`);
  await mkdir(path.dirname(file), { recursive: true });
  await writeFile(file, `${JSON.stringify({ daemon: program.name, machine, settings, summary, samples }, null, 1)}\n`);
}
