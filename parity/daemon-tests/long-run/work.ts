// What people and programs do with a daemon, in fast sequence. Each kind of work goes on until it is told to stop.
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { once } from "node:events";
import { connect, createServer, type Socket } from "node:net";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { WebSocket } from "ws";
import type { DaemonClient } from "../support/daemon-client.ts";
import { git, type Project, PROVIDERS, World } from "./world.ts";

export interface Shift {
  /** The work in hand is finished, but nothing new begins. */
  over: boolean;
}

type Provider = (typeof PROVIDERS)[number];
type Work = (world: World, client: DaemonClient, shift: Shift) => Promise<void>;

const TURN_LIMIT_MS = 60_000;

/** How long a request may still fail because the worker of the terminals was ended. */
const AFTER_A_BREAK_MS = 5_000;

/** Goes on with one kind of work, whatever goes wrong. A lost connection is made again. */
export async function goOn(world: World, name: string, work: Work, shift: Shift): Promise<void> {
  let client: DaemonClient | null = null;
  while (!shift.over) {
    const { breaks } = world;
    try {
      client ??= await world.connect();
      await work(world, client, shift);
    } catch (error) {
      // Terminals fail when their worker is ended on purpose.
      const isExpected = world.breaks !== breaks || performance.now() - world.brokenAt < AFTER_A_BREAK_MS;
      if (!isExpected) world.problem(`${name}: ${firstLine(error)}`, error);
      await client?.close().catch(() => undefined);
      client = null;
      await delay(500);
    }
  }
  await client?.close().catch(() => undefined);
}

/** Without ids and numbers, so that the same mistake has the same name. */
function firstLine(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  return text.split("\n")[0]!.replace(/[0-9a-f]{8}-[0-9a-f-]{27}|\d+/g, "#").slice(0, 160);
}

/** Collects what an agent says while it says it. */
async function hear(client: DaemonClient, agent: string): Promise<{ text: () => string; stop: () => void }> {
  let said = "";
  const stop = client.on("agent_stream", ({ payload }) => {
    if (payload.agentId !== agent || payload.event.type !== "timeline") return;
    const { item } = payload.event;
    if (item.type === "assistant_message") said += item.text;
  });
  const watch = client.observeTimeline([agent]);
  await watch.ready;
  return {
    text: () => said,
    stop: () => {
      stop();
      void watch.release().catch(() => undefined);
    },
  };
}

export async function savedText(client: DaemonClient, agent: string): Promise<string> {
  const { entries } = await client.fetchAgentTimeline(agent, { limit: 0 });
  return entries.map(({ item }) => (item.type === "assistant_message" ? item.text : "")).join("");
}

/** What an agent that counts has said must be a few counts from 1 on, each without a gap. */
function countsRight(text: string): boolean {
  const numbers = text.split(/\s+/).filter(Boolean).map(Number);
  return numbers.every((number, index) => number === 1 || number === numbers[index - 1]! + 1);
}

function aPrompt(world: World, provider: Provider): string {
  if (provider === "talker") return `TALK ${world.pick([5, 50, 300, 1_500])}`;
  if (provider === "codex" && world.number(3) === 0) return "Run the command `seq 1 5000`";
  return `Please respond with exactly: token ${world.number(1_000_000)}`;
}

/** Waits until the client heard what is saved. The last words may come a moment after the end of the turn. */
async function compare(world: World, client: DaemonClient, agent: string, provider: Provider, heard: () => string) {
  let saved = "";
  for (let attempt = 0; attempt < 30; attempt++) {
    saved = await savedText(client, agent);
    if (saved === heard()) break;
    await delay(100);
  }
  if (saved !== heard()) {
    world.problem(`${provider}: a client heard something else than what is saved`, `${heard()}\n---\n${saved}`);
  }
  if (provider === "talker" && !countsRight(saved)) world.problem("talker: text was lost or repeated", saved);
}

async function create(world: World, client: DaemonClient, provider: Provider, at: Project): Promise<string> {
  const options = { provider, cwd: at.folder, workspaceId: at.workspace, title: `A ${provider}` };
  return (await world.timed(`create ${provider}`, client.createAgent(options))).id;
}

/** Agents that start, answer, get interrupted, and are put away. */
export const agents: Work = async (world, client, shift) => {
  const provider = world.pick(PROVIDERS);
  const agent = await create(world, client, provider, world.pick(world.projects));
  const ear = await hear(client, agent);
  try {
    for (let turns = 1 + world.number(4); turns > 0 && !shift.over; turns--) {
      await world.timed("send", client.sendMessage(agent, aPrompt(world, provider)));
      const what = world.number(4);
      if (what === 0) {
        await delay(world.number(800));
        await world.timed("cancel", client.cancelAgent(agent));
      }
      // This one stops the turn before it, or waits for it.
      if (what === 1) await client.sendMessage(agent, aPrompt(world, provider));
      const { status } = await client.waitForFinish(agent, TURN_LIMIT_MS);
      if (status !== "idle") world.problem(`${provider}: a turn ended as ${status}`, agent);
    }
    await compare(world, client, agent, provider, ear.text);
  } finally {
    ear.stop();
  }
  const fate = world.number(10);
  if (fate < 7) await world.timed("archive agent", client.archiveAgent(agent));
  else if (fate < 9) await world.timed("delete agent", client.deleteAgent(agent));
  // The others stay until the end of the round.
};

/** Agents that stay for the whole run, and mostly wait. */
export function residents(ids: Map<Provider, string>): Work {
  return async (world, client) => {
    const provider = world.pick(PROVIDERS);
    let agent = ids.get(provider);
    if (!agent) {
      agent = await create(world, client, provider, world.projects[0]!);
      ids.set(provider, agent);
    }
    const before = (await savedText(client, agent)).length;
    const ear = await hear(client, agent);
    await client.sendMessage(agent, aPrompt(world, provider));
    const { status } = await client.waitForFinish(agent, TURN_LIMIT_MS);
    if (status !== "idle") world.problem(`${provider}: a turn of a resident ended as ${status}`, agent);
    // Only this turn was heard.
    const saved = async () => (await savedText(client, agent)).slice(before);
    for (let attempt = 0; attempt < 30 && (await saved()) !== ear.text(); attempt++) await delay(100);
    if ((await saved()) !== ear.text()) {
      world.problem(`${provider}: a resident's turn was heard differently`, `${ear.text()}\n---\n${await saved()}`);
    }
    ear.stop();
    await delay(3_000);
  };
}

/** Worktrees that are made, used and archived. */
export const worktrees: Work = async (world, client) => {
  const project = world.pick(world.projects);
  const name = `tree-${Date.now()}`;
  const made = await world.timed(
    "create worktree",
    client.createWorkspace({
      source: {
        kind: "worktree",
        cwd: project.folder,
        action: "branch-off",
        refName: "main",
        branchName: name,
        worktreeSlug: name,
      },
    }),
  );
  if (!made.workspace) throw new Error(made.error ?? "No worktree was made");
  const { id, workspaceDirectory: folder } = made.workspace;
  writeFileSync(path.join(folder, "new.txt"), "New\n");
  await world.timed("read diff", client.getCheckoutDiff(folder, { mode: "uncommitted" }));
  if (world.number(2) === 0) {
    const agent = await create(world, client, "codex", { folder, workspace: id });
    await client.sendMessage(agent, "Run the command `pwd && sleep 0.2`");
    // Half of them still work when the worktree goes.
    if (world.number(2) === 0) await client.waitForFinish(agent, TURN_LIMIT_MS);
  }
  if (world.number(2) === 0) await client.createTerminal(folder, "In the tree", undefined, { workspaceId: id });
  git(folder, "add", ".");
  git(folder, "commit", "-qm", "From outside");
  await world.timed("archive worktree", client.archiveWorkspace(id, undefined, { force: true }));
  for (let attempt = 0; attempt < 100 && existsSync(folder); attempt++) await delay(100);
  if (existsSync(folder)) world.problem("An archived worktree is still on disk", folder);
};

/** Terminals with much output. */
export const terminals: Work = async (world, client) => {
  const project = world.pick(world.projects);
  const { terminal, error } = await world.timed(
    "create terminal",
    client.createTerminal(project.folder, "Loud", undefined, { workspaceId: project.workspace }),
  );
  if (!terminal) throw new Error(error ?? "No terminal was made");
  await client.subscribeTerminal(terminal.id);
  client.sendTerminalInput(terminal.id, { type: "input", data: "seq 1 40000; echo DONE-$((40 + 2))\r" });
  let reader = client;
  // Somebody else goes on when the first one leaves in the middle.
  if (world.number(3) === 0) reader = await world.connect();
  const [began, breaks] = [Date.now(), world.breaks];
  while (true) {
    // It went away together with its worker.
    if (world.breaks !== breaks) return;
    const { lines } = await reader.captureTerminal(terminal.id, { stripAnsi: true });
    if (lines.includes("DONE-42")) break;
    if (Date.now() - began > 30_000) {
      world.problem("A terminal never finished its output", lines.slice(-5).join("\n"));
      break;
    }
    await delay(100);
  }
  if (world.number(2) === 0) await world.timed("kill terminal", client.killTerminal(terminal.id));
  else client.sendTerminalInput(terminal.id, { type: "input", data: "exit\r" });
  if (reader !== client) await reader.close();
};

/** Whether a client loses its connection and then has one again, within 20 s. */
async function connectedAgain(client: DaemonClient): Promise<boolean> {
  let lost = false;
  let stop = () => {};
  const again = new Promise<true>((resolve) => {
    stop = client.subscribeConnectionStatus(({ status }) => {
      if (status !== "connected") lost = true;
      else if (lost) resolve(true);
    });
  });
  const back = await Promise.race([again, delay(20_000, false, { ref: false })]);
  stop();
  return back;
}

/** Clients that lose their connection in the middle and come back. */
export const visitors: Work = async (world, client) => {
  const sockets = new Set<Socket>();
  const wire = createServer((near) => {
    const far = connect(world.daemon.port, "127.0.0.1");
    for (const [from, to] of [[near, far], [far, near]] as const) {
      sockets.add(from);
      from.pipe(to);
      from.on("error", () => undefined).on("close", () => {
        sockets.delete(from);
        to.destroy();
      });
    }
  }).listen(0, "127.0.0.1");
  await once(wire, "listening");
  const address = wire.address() as { port: number };
  const visitor = await world.connect({ url: `ws://127.0.0.1:${address.port}/ws`, reconnect: true });
  try {
    await visitor.fetchAgents({ subscribe: {} });
    await visitor.fetchWorkspaces({ subscribe: {} });
    const { entries } = await client.fetchAgents({ scope: "active" });
    if (entries.length > 0) visitor.observeTimeline(entries.slice(0, 5).map(({ agent }) => agent.id));
    for (let times = world.number(3); times >= 0; times--) {
      await delay(world.number(500));
      const back = connectedAgain(visitor);
      for (const socket of sockets) socket.destroy();
      if (!(await back)) world.problem("A client did not get its connection back");
      await world.timed("list after a reconnect", visitor.fetchAgents({ scope: "active" }));
    }
  } finally {
    await visitor.close();
    wire.close();
    for (const socket of sockets) socket.destroy();
  }
  // One that connects and never says who it is.
  const silent = new WebSocket(world.daemon.url).on("error", () => undefined);
  await Promise.race([once(silent, "open"), delay(2_000)]);
  silent.terminate();
};

/** Changes of files and Git that the daemon did not make. */
export const outside: Work = async (world, client) => {
  const { folder } = world.pick(world.projects);
  const file = path.join(folder, `part-${world.number(10)}`, "changed.txt");
  writeFileSync(file, `${Date.now()}\n`.repeat(world.number(200)));
  const what = world.number(4);
  if (what === 0) {
    const many = path.join(folder, "many");
    mkdirSync(many, { recursive: true });
    for (let index = 0; index < 300; index++) writeFileSync(path.join(many, `${index}.txt`), "x\n");
    await delay(300);
    rmSync(many, { recursive: true, force: true });
  }
  if (what === 1) {
    git(folder, "add", ".");
    git(folder, "commit", "-qm", "From outside", "--allow-empty");
  }
  if (what === 2) git(folder, "branch", `branch-${Date.now()}`);
  await world.timed("read status", client.getCheckoutStatus(folder));
  await delay(500);
};
