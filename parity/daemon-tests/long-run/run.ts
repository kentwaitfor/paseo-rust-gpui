// Works a daemon hard for a long time and looks for what grows, what stays behind and what clients see wrongly. See
// README.md. Usage: node long-run/run.ts [--daemon <program>] [--minutes 60] [--round 180] [--seed 1] [--out <folder>]
// Without --daemon it runs the original.
import { appendFileSync, mkdirSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import type { DaemonClient } from "../support/daemon-client.ts";
import { isRunning } from "../support/codex-stand-in.ts";
import { listTerminalWorkerRecords } from "../support/original-terminals.ts";
import { descendants, lines, type Process, processes, size, use } from "./processes.ts";
import * as work from "./work.ts";
import { World } from "./world.ts";

const { values } = parseArgs({
  options: {
    daemon: { type: "string" },
    minutes: { type: "string", default: "60" },
    round: { type: "string", default: "180" },
    seed: { type: "string", default: "1" },
    out: { type: "string", default: path.join(os.tmpdir(), "paseo-long-run") },
  },
});
if (values.daemon) process.env.PARITY_DAEMON = path.resolve(values.daemon);
else delete process.env.PARITY_DAEMON;

/** Work, and then rest until the daemon is idle again. */
const ROUND = { work: Number(values.round) * 1000, settle: 15_000, idle: 20_000 };
const minutes = Number(values.minutes);
const rounds = Math.max(2, Math.round((minutes * 60_000) / (ROUND.work + ROUND.settle + ROUND.idle + 10_000)));
/** No restart in the first half, because growth only shows while one process goes on. */
const interruptions = new Map<number, "restart" | "crash" | "terminal worker">([
  [Math.floor(rounds * 0.25), "terminal worker"],
  [Math.floor(rounds * 0.6), "restart"],
  [Math.floor(rounds * 0.75), "crash"],
  [Math.floor(rounds * 0.85), "terminal worker"],
  [Math.floor(rounds * 0.9), "restart"],
]);

const out = path.resolve(values.out);
mkdirSync(out, { recursive: true });
const samples = path.join(out, "samples.jsonl");
writeFileSync(samples, "");
const temporary = path.join(realpathSync(out), "temporary");
mkdirSync(temporary, { recursive: true });

const world = await World.start(Number(values.seed), temporary);
const residents = new Map<never, string>();
/** Every process that the daemon or one of its programs ever started, as far as anybody looked. */
const seen = new Map<number, string>();

async function terminalWorkers(): Promise<number[]> {
  const files = await listTerminalWorkerRecords(world.daemon.paseoHome);
  return files.flatMap((file) => ("record" in file ? [file.record.pid] : [])).filter(isRunning);
}

async function ours() {
  const all = await processes();
  const workers = await terminalWorkers();
  const everything = descendants(all, [world.daemon.pid, ...workers]);
  for (const { pid, began } of everything) seen.set(pid, began);
  // The programs of agents are not the daemon's own.
  const isStandIn = ({ command }: { command: string }) => command.includes("stand-ins") || command.includes("talker.cjs");
  const agents = descendants(all, everything.filter(isStandIn).map(({ pid }) => pid));
  const agentIds = new Set(agents.map(({ pid }) => pid));
  return { own: everything.filter(({ pid }) => !agentIds.has(pid)), agents };
}

type Seen = Map<string, string>;

/** What a client that listens all the time knows about agents and workspaces. */
async function observe(client: DaemonClient): Promise<{ agents: Seen; workspaces: Seen }> {
  const [agents, workspaces]: [Seen, Seen] = [new Map(), new Map()];
  client.on("agent_update", ({ payload }) => {
    if (payload.kind === "remove") agents.delete(payload.agentId);
    else agents.set(payload.agent.id, inShort(payload.agent));
  });
  client.on("workspace_update", ({ payload }) => {
    if (payload.kind === "remove") workspaces.delete(payload.id);
    else workspaces.set(payload.workspace.id, payload.workspace.name);
  });
  await client.fetchAgents({ scope: "active", subscribe: {} }).then(({ entries }) => {
    for (const { agent } of entries) agents.set(agent.id, inShort(agent));
  });
  await client.fetchWorkspaces({ subscribe: {} }).then(({ entries }) => {
    for (const { id, name } of entries) workspaces.set(id, name);
  });
  return { agents, workspaces };
}

function inShort(agent: { title?: string | null; status: string; archivedAt?: string | null }): string {
  return JSON.stringify([agent.title, agent.status, agent.archivedAt ?? null]);
}

async function fetched(client: DaemonClient): Promise<{ agents: Seen; workspaces: Seen }> {
  const [agents, workspaces] = [await client.fetchAgents({ scope: "active" }), await client.fetchWorkspaces()];
  return {
    agents: new Map(agents.entries.map(({ agent }) => [agent.id, inShort(agent)])),
    workspaces: new Map(workspaces.entries.map(({ id, name }) => [id, name])),
  };
}

function differences(before: Seen, after: Seen): string[] {
  const ids = new Set([...before.keys(), ...after.keys()]);
  return [...ids]
    .filter((id) => before.get(id) !== after.get(id))
    .map((id) => `${id}: ${before.get(id)} / ${after.get(id)}`);
}

/** Everything that must be the same after a restart. */
async function saved(client: DaemonClient): Promise<Seen> {
  const { agents, workspaces } = await fetched(client);
  // The program of an agent does not go on by itself after a restart, so an idle one is "closed" then.
  const calm = [...agents].map(([id, text]) => [id, text.replace('"closed"', '"idle"')] as const);
  const all: Seen = new Map([...workspaces, ...calm]);
  for (const id of agents.keys()) all.set(`what ${id} said`, await work.savedText(client, id));
  return all;
}

/** Puts away everything but the residents and the projects. */
async function tidy(client: DaemonClient): Promise<void> {
  const stay = new Set(residents.values());
  for (const { agent } of (await client.fetchAgents({ scope: "active" })).entries) {
    if (!stay.has(agent.id)) await client.archiveAgent(agent.id);
  }
  for (const { id } of (await client.listTerminals(undefined, undefined, {})).terminals) await client.killTerminal(id);
}

/**
 * A server of OpenCode has a process group of its own, so it outlives a crash. The next daemon ends it if its record fits,
 * but the stand-in runs under another name than the program that was started. It would be found at the end otherwise.
 */
async function endThoseThatGoOn(programs: Process[], kind: string): Promise<void> {
  const now = await processes();
  const left = programs.filter(({ pid, began }) => now.get(pid)?.began === began);
  if (left.length === 0) return;
  if (kind === "crash") console.log(`  ${left.length} programs of agents outlived the crash`);
  else world.problem("Programs of agents outlived a restart", left.map(({ command }) => command).join("\n"));
  for (const { pid } of left) process.kill(pid, "SIGKILL");
}

async function interrupt(kind: "restart" | "crash" | "terminal worker", client: DaemonClient): Promise<void> {
  console.log(`  ${kind}`);
  if (kind === "terminal worker") {
    world.breaks += 1;
    world.brokenAt = performance.now();
    for (const pid of await terminalWorkers()) process.kill(pid, "SIGKILL");
    return;
  }
  const before = await saved(client);
  await client.close();
  const { agents } = await ours();
  world.interrupted = true;
  if (kind === "restart") await world.timed("restart", world.daemon.restart());
  else await world.timed("crash and start", world.daemon.crash());
  world.interrupted = false;
  await endThoseThatGoOn(agents, kind);
  const again = await world.connect();
  const changes = differences(before, await saved(again));
  if (changes.length > 0) world.problem(`After a ${kind} something else is saved`, changes.join("\n"));
  await again.close();
}

const middle = (numbers: number[]) => numbers.toSorted((a, b) => a - b)[Math.floor(numbers.length / 2)] ?? 0;

async function rest(round: number): Promise<void> {
  const began = await ours();
  const before = await use(began.own);
  await delay(ROUND.idle);
  const { own, agents } = await ours();
  const after = await use(own);
  const home = world.daemon.paseoHome;
  const sample = {
    round,
    own: { ...after, seconds: undefined },
    idlePercent: Math.round(((after.seconds - before.seconds) / (ROUND.idle / 1000)) * 1000) / 10,
    commands: own.map(({ command, megabytes }) => `${Math.round(megabytes)} MB ${command.slice(0, 90)}`),
    agentPrograms: agents.length,
    home: size(home),
    parts: Object.fromEntries(readdirSync(home).map((name) => [name, size(path.join(home, name)).megabytes])),
    output: { ...size(world.daemon.logFile), lines: lines(world.daemon.logFile) },
    temporary: size(temporary),
    requests: Object.fromEntries(
      [...world.times].map(([kind, times]) => [
        kind,
        { count: times.length, middle: Math.round(middle(times)), longest: Math.round(Math.max(...times)) },
      ]),
    ),
  };
  world.times = new Map();
  appendFileSync(samples, `${JSON.stringify(sample)}\n`);
  console.log(
    `round ${round + 1}/${rounds}: ${after.megabytes} MB, ${after.files} files, ${after.threads} threads, ` +
      `${after.processes} processes and ${agents.length} of agents, ${sample.idlePercent}% idle, ` +
      `home ${sample.home.megabytes} MB in ${sample.home.files} files`,
  );
}

const look = setInterval(() => void ours().catch(() => undefined), 2_000);
try {
  for (let round = 0; round < rounds; round++) {
    const client = await world.connect();
    const known = await observe(client);
    const shift: work.Shift = { over: false };
    const all = [
      ...[1, 2, 3].map(() => work.goOn(world, "agents", work.agents, shift)),
      work.goOn(world, "residents", work.residents(residents), shift),
      work.goOn(world, "worktrees", work.worktrees, shift),
      ...[1, 2].map(() => work.goOn(world, "terminals", work.terminals, shift)),
      work.goOn(world, "visitors", work.visitors, shift),
      work.goOn(world, "outside", work.outside, shift),
    ];
    const what = interruptions.get(round);
    await delay(ROUND.work / 2);
    if (what === "terminal worker") await interrupt(what, client);
    await delay(ROUND.work / 2);
    shift.over = true;
    await Promise.all(all);
    await tidy(client);
    await delay(ROUND.settle);
    const now = await fetched(client);
    for (const kind of ["agents", "workspaces"] as const) {
      const changes = differences(known[kind], now[kind]);
      if (changes.length > 0) world.problem(`A client that listens knows other ${kind}`, changes.join("\n"));
    }
    await rest(round);
    if (what && what !== "terminal worker") await interrupt(what, client);
    await client.close();
  }
  const client = await world.connect();
  for (const id of residents.values()) await client.archiveAgent(id);
  await client.close();
} finally {
  clearInterval(look);
  await ours();
  // Not `world.daemon.stop()`, because that also ends what the daemon left running.
  const { pid } = world.daemon;
  process.kill(pid, "SIGTERM");
  const asked = Date.now();
  while (isRunning(pid) && Date.now() - asked < 30_000) await delay(50);
  if (isRunning(pid)) world.problem("The daemon did not stop within 30 s");
  console.log(`stopped in ${Date.now() - asked} ms`);
  await delay(5_000);
}

const left = await processes();
const behind = [...seen].filter(([pid, began]) => left.get(pid)?.began === began).map(([pid]) => left.get(pid)!);
if (behind.length > 0) {
  world.problem("Programs still run after the end", behind.map(({ pid, command }) => `${pid} ${command}`).join("\n"));
}
const remains = readdirSync(temporary);
if (remains.length > 0) world.problem("Files are left in the temporary folder", remains.slice(0, 40).join("\n"));
for (const { pid } of behind) process.kill(pid, "SIGKILL");
writeFileSync(path.join(out, "problems.json"), JSON.stringify(Object.fromEntries(world.problems), null, 2));
await world.daemon.close();
console.log(`${world.problems.size} kinds of problems. See ${out}`);
process.exit(world.problems.size > 0 ? 1 : 0);
