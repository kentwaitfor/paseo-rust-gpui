// Stands in for the `codex` program. It speaks the part of `codex app-server` that the daemons use:
// JSON-RPC over stdin and stdout, one message a line. It has no model and uses no network.
import { type ChildProcess, type ChildProcessByStdio, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import type { Readable } from "node:stream";
import { commandIn, replyTo } from "./replies.ts";

type Fields = Record<string, unknown>;

const HOME = path.join(os.homedir(), ".codex");
/** A test can choose another one. See support/codex-stand-in.ts. */
const OTHER_VERSION = path.join(HOME, "stand-in-version");
const VERSION = existsSync(OTHER_VERSION) ? readFileSync(OTHER_VERSION, "utf8") : "0.180.0";
/** Later versions cannot take turns off the end of a conversation. */
const HAS_ROLLBACK = Number(VERSION.split(".")[1]) < 156;
/** The skills that a test gives the program. See support/codex-stand-in.ts. */
const SKILLS = path.join(HOME, "stand-in-skills.json");
const MODES = path.join(HOME, "stand-in-modes.json");
/** With this file, a message can join a turn that runs. */
const COMPACTS = path.join(HOME, "stand-in-compacts");
const STEERS = path.join(HOME, "stand-in-steers");
const LOG = path.join(HOME, "stand-in.jsonl");
const HAS_GOALS = process.argv.join(" ").includes("--enable goals");
const INVALID_REQUEST = -32600;
const METHOD_NOT_FOUND = -32601;
const INTERNAL_ERROR = -32603;
const EFFORTS = ["low", "medium", "high"].map((reasoningEffort) => ({
  reasoningEffort,
  description: `${reasoningEffort} effort`,
}));
const MODELS = ["gpt-5.4-mini", "gpt-5.4"].map((id, index) => ({
  id,
  model: id,
  displayName: id,
  description: `Stand-in for ${id}`,
  hidden: false,
  isDefault: index === 0,
  supportedReasoningEfforts: EFFORTS,
  defaultReasoningEffort: "low",
  serviceTiers: [],
}));

class RpcError extends Error {
  readonly code: number;

  constructor(code: number, message: string) {
    super(message);
    this.code = code;
  }
}

interface Turn {
  id: string;
  /** Called when the daemon stops the turn. */
  stop: () => void;
  stopped: Promise<"stopped">;
}

/** A conversation. Like the real one, it is written down with its first turn. */
interface Thread {
  id: string;
  cwd: string;
  approvalPolicy: string;
  archived: boolean;
  prompts: string[];
  /** The turns of the prompts. */
  turns: string[];
  turn: Turn | null;
  goal?: string;
}

const threads = new Map<string, Thread>();
const processes = new Map<string, ChildProcess>();
const asked = new Map<number, (result: Fields) => void>();
let nextQuestion = 0;

function send(message: Fields): void {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

function notify(method: string, params: Fields): void {
  send({ method, params });
}

function ask(method: string, params: Fields): Promise<Fields> {
  const id = nextQuestion++;
  send({ id, method, params });
  return new Promise((resolve) => asked.set(id, resolve));
}

const savedAt = (id: string) => path.join(HOME, "stand-in-threads", `${id}.json`);

function save(thread: Thread): void {
  mkdirSync(path.dirname(savedAt(thread.id)), { recursive: true });
  writeFileSync(savedAt(thread.id), JSON.stringify({ ...thread, turn: null }));
}

function saved(params: Fields): Thread {
  const id = String(params.threadId);
  if (!existsSync(savedAt(id))) {
    throw new RpcError(INVALID_REQUEST, `no rollout found for thread id ${id}`);
  }
  return JSON.parse(readFileSync(savedAt(id), "utf8")) as Thread;
}

function loaded(params: Fields): Thread {
  const thread = threads.get(String(params.threadId));
  if (!thread) throw new RpcError(INVALID_REQUEST, `thread not found: ${String(params.threadId)}`);
  return thread;
}

function setArchived(params: Fields, archived: boolean): Fields {
  save({ ...saved(params), archived });
  return {};
}

/** A test can hold a kind of request, or let one fail, with a file. See support/codex-stand-in.ts. */
async function obeyTest(method: string, params: Fields): Promise<void> {
  const file = (folder: string) => path.join(HOME, folder, method.replaceAll("/", "_"));
  while (existsSync(file("stand-in-hold"))) await new Promise((resolve) => setTimeout(resolve, 20));
  const failure = file("stand-in-fail");
  if (!existsSync(failure)) return;
  const { message, containing, always } = JSON.parse(readFileSync(failure, "utf8")) as Record<string, string>;
  if (!JSON.stringify(params).includes(containing)) return;
  if (!always) rmSync(failure);
  throw new RpcError(INTERNAL_ERROR, message);
}

const answers: Record<string, (params: Fields) => Fields> = {
  initialize: () => ({ userAgent: `codex_cli_rs/${VERSION}` }),
  "model/list": () => ({ data: MODELS, nextCursor: null }),
  "config/read": () => ({ config: {} }),
  "collaborationMode/list": () => ({ data: existsSync(MODES) ? JSON.parse(readFileSync(MODES, "utf8")) : [] }),
  "skills/list": () => ({ data: existsSync(SKILLS) ? [{ skills: JSON.parse(readFileSync(SKILLS, "utf8")) }] : [] }),
  "thread/loaded/list": () => ({ data: [...threads.keys()] }),
  "thread/start": (params) => {
    const thread: Thread = {
      id: randomUUID(),
      cwd: String(params.cwd),
      approvalPolicy: String(params.approvalPolicy ?? "on-request"),
      archived: false,
      prompts: [],
      turns: [],
      turn: null,
    };
    threads.set(thread.id, thread);
    if (!params.ephemeral) void obeyOwnTurns(thread);
    return { thread: { id: thread.id } };
  },
  "thread/resume": (params) => {
    const thread = saved(params);
    if (thread.archived) {
      throw new RpcError(INVALID_REQUEST, `session ${thread.id} is archived. Unarchive it first.`);
    }
    threads.set(thread.id, thread);
    return { thread: { id: thread.id, turns: [] } };
  },
  // The model would read them. The stand-in's replies do not depend on them.
  "thread/inject_items": (params) => {
    loaded(params);
    return {};
  },
  "thread/read": (params) => {
    const { id, prompts, turns } = saved(params);
    const shownTurns = turns.map((turn, index) => ({
      id: turn,
      status: "completed",
      items: [userMessage(turn, prompts[index] ?? ""), ...questions(turn, prompts[index] ?? "")],
    }));
    return { thread: { id, turns: params.includeTurns ? shownTurns : [] } };
  },
  "thread/fork": (params) => {
    const { cwd, approvalPolicy, prompts, turns } = saved(params);
    const end = params.beforeTurnId ? turns.indexOf(String(params.beforeTurnId)) : turns.length;
    if (end < 0) throw new RpcError(INVALID_REQUEST, "turn not found");
    return {
      thread: { id: copy({ cwd, approvalPolicy, prompts, turns }, end) },
      model: params.model,
      modelProvider: "openai",
      serviceTier: params.serviceTier,
      cwd,
      approvalPolicy,
      approvalsReviewer: "user",
      sandbox: { type: "workspaceWrite" },
    };
  },
  "thread/rollback": (params) => {
    if (!HAS_ROLLBACK) throw new RpcError(METHOD_NOT_FOUND, "thread/rollback was removed");
    const thread = loaded(params);
    const end = Math.max(0, thread.turns.length - Number(params.numTurns));
    Object.assign(thread, { prompts: thread.prompts.slice(0, end), turns: thread.turns.slice(0, end) });
    save(thread);
    return { thread: { id: thread.id, turns: [] } };
  },
  "thread/archive": (params) => setArchived(params, true),
  "thread/unarchive": (params) => setArchived(params, false),
  "thread/compact/start": (params) => {
    const thread = loaded(params);
    setImmediate(() => compact(thread));
    return {};
  },
  "thread/goal/set": (params) => {
    if (!HAS_GOALS) throw new RpcError(INVALID_REQUEST, "goals feature is disabled");
    const thread = loaded(params);
    thread.goal = String(params.objective ?? thread.goal ?? "");
    const { goal } = thread;
    if (params.status === "active") setImmediate(() => ownTurn(thread, (about) => say(about, `Worked on: ${goal}`)));
    return { goal: { threadId: thread.id, objective: goal, status: params.status } };
  },
  "thread/goal/clear": (params) => {
    if (!HAS_GOALS) throw new RpcError(INVALID_REQUEST, "goals feature is disabled");
    loaded(params).goal = undefined;
    return { cleared: true };
  },
  "thread/backgroundTerminals/list": () => ({
    data: [...processes].map(([processId, child]) => ({ processId, command: child.spawnargs.at(-1) })),
    nextCursor: null,
  }),
  "thread/backgroundTerminals/terminate": (params) => {
    const child = processes.get(String(params.processId));
    if (child?.pid) process.kill(-child.pid, "SIGKILL");
    return { terminated: Boolean(child) };
  },
  "turn/start": (params) => {
    const thread = loaded(params);
    if (thread.turn) throw new RpcError(INVALID_REQUEST, "a turn is already active");
    let stop = () => {};
    const stopped = new Promise<"stopped">((resolve) => (stop = () => resolve("stopped")));
    const turn: Turn = { id: randomUUID(), stop, stopped };
    thread.turn = turn;
    if (params.approvalPolicy) thread.approvalPolicy = String(params.approvalPolicy);
    const prompt = promptOf(params);
    const earlier = [...thread.prompts];
    thread.prompts.push(prompt);
    thread.turns.push(turn.id);
    save(thread);
    setImmediate(() => void play(thread, turn, prompt, earlier));
    return { turn: shown(turn, "inProgress") };
  },
  "turn/steer": (params) => {
    if (!existsSync(STEERS)) throw new RpcError(METHOD_NOT_FOUND, "The stand-in does not know turn/steer");
    const { id, turn } = loaded(params);
    if (!turn) throw new RpcError(INVALID_REQUEST, "no active turn to steer");
    const item = { ...userMessage(randomUUID(), promptOf(params)), clientId: params.clientUserMessageId ?? null };
    setImmediate(() => notify("item/completed", { threadId: id, turnId: turn.id, item }));
    return { turnId: turn.id };
  },
  "turn/interrupt": (params) => {
    const { turn } = loaded(params);
    if (!turn) throw new RpcError(INVALID_REQUEST, "no active turn to interrupt");
    if (turn.id !== params.turnId) {
      const message = `expected active turn id ${String(params.turnId)} but found ${turn.id}`;
      throw new RpcError(INVALID_REQUEST, message);
    }
    turn.stop();
    return {};
  },
};

/** Goes on with the first turns of a thread in a new one. */
function copy(from: Pick<Thread, "cwd" | "approvalPolicy" | "prompts" | "turns">, end: number): string {
  const prompts = from.prompts.slice(0, end);
  const turns = from.turns.slice(0, end);
  const thread: Thread = { ...from, id: randomUUID(), archived: false, prompts, turns, turn: null };
  threads.set(thread.id, thread);
  save(thread);
  return thread.id;
}

function userMessage(turn: string, text: string): Fields {
  return { type: "userMessage", id: `user_${turn}`, content: [{ type: "text", text }] };
}

/** What the model wants to know without waiting for it. Each line "ASK Which? | this | that" is one question. */
function questions(turn: string, prompt: string): Fields[] {
  const asked = [...prompt.matchAll(/^ASK (.+)$/gm)].map(([, line]) => {
    const [title, ...options] = (line ?? "").split(" | ");
    return { title, options };
  });
  const item = { type: "agentMessage", id: `ask_${turn}`, text: "", delivery: "async", questions: asked };
  return asked.length > 0 ? [item] : [];
}

/**
 * What the user's own checks say about a message. Each line "HOOK blocked | feedback: Why" is one of them. Those at
 * the beginning refuse the message, unless a line says "TAKEN".
 */
function runHooks(about: Fields, prompt: string): void {
  for (const [, status, rest] of prompt.matchAll(/^HOOK (\w+)(?: \| (.+))?$/gm)) {
    const entries = (rest?.split(" | ") ?? []).map((entry) => {
      const [kind, text] = entry.split(": ");
      return { kind, text };
    });
    notify("hook/completed", { ...about, run: { eventName: "userPromptSubmit", status, entries } });
  }
}

function promptOf(params: Fields): string {
  const input = params.input as Array<{ type: string; text?: string }>;
  return input.map((part) => (part.type === "text" ? (part.text ?? "") : "")).join("");
}

function shown(turn: Turn, status: string): Fields {
  return { id: turn.id, items: [], status, error: null };
}

async function play(thread: Thread, turn: Turn, prompt: string, earlier: string[]): Promise<void> {
  const about = { threadId: thread.id, turnId: turn.id };
  notify("turn/started", { threadId: thread.id, turn: shown(turn, "inProgress") });
  const refused = prompt.startsWith("HOOK ");
  if (refused) runHooks(about, prompt);
  if (refused && !prompt.includes("\nTAKEN")) {
    thread.turn = null;
    notify("turn/completed", { threadId: thread.id, turn: shown(turn, "completed") });
    return;
  }
  const item = userMessage(turn.id, prompt);
  notify("item/started", { ...about, item });
  notify("item/completed", { ...about, item });
  if (!refused) runHooks(about, prompt);
  for (const question of questions(turn.id, prompt)) {
    notify("item/started", { ...about, item: question });
    notify("item/completed", { ...about, item: question });
  }
  const command = commandIn(prompt);
  let outcome: "done" | "stopped" = "done";
  if (prompt.startsWith("Emit a turn failure.")) return fail(thread, turn);
  if (prompt.includes("HOLD_CHILD")) outcome = await turn.stopped;
  else if (prompt === "SAY_WHAT_THE_TEST_SAYS") return sayWhatTheTestSays(thread, turn);
  else if (prompt.startsWith(LEAVE)) startCommand(thread, prompt.slice(LEAVE.length));
  else if (command) outcome = await runCommand(thread, turn, command);
  else if (prompt.startsWith("SCREENSHOT ")) showScreenshot(about, Number(prompt.slice("SCREENSHOT ".length)));
  else if (prompt.startsWith("EDIT ")) edit(about, prompt.slice("EDIT ".length));
  else if (prompt === "Emit a provider child") showChild(about);
  const steps = /^PLAN (.+)$/m.exec(prompt)?.[1]?.split(" | ");
  if (steps) notify("turn/plan/updated", { ...about, plan: steps.map((step) => ({ step, status: "pending" })) });
  const plan = /^PROPOSE (.+)/s.exec(prompt)?.[1];
  if (plan) {
    const proposed = { type: "plan", id: `plan_${turn.id}`, text: plan };
    notify("item/started", { ...about, item: { ...proposed, text: "" } });
    notify("item/completed", { ...about, item: proposed });
  }
  const late = prompt === "COMPACT" ? shorten(about) : () => {};
  const warning = /^WARN (.+)$/m.exec(prompt)?.[1];
  if (warning) notify("warning", { threadId: thread.id, message: warning });
  if (outcome === "done" && !prompt.endsWith("without replying")) say(about, replyTo(prompt, earlier));
  // The conversation is free before the daemon hears that the turn is over.
  thread.turn = null;
  const status = outcome === "done" ? "completed" : "interrupted";
  notify("turn/completed", { threadId: thread.id, turn: shown(turn, status) });
  late();
}

function fail(thread: Thread, turn: Turn): void {
  thread.turn = null;
  const error = { message: "Requested stand-in failure" };
  notify("turn/completed", { threadId: thread.id, turn: { ...shown(turn, "failed"), error } });
}

/** A whole turn that the program starts itself. */
function ownTurn(thread: Thread, work: (about: Fields) => void): void {
  const turnId = randomUUID();
  const turn = (status: string) => ({ id: turnId, items: [], status, error: null });
  notify("turn/started", { threadId: thread.id, turn: turn("inProgress") });
  work({ threadId: thread.id, turnId });
  notify("turn/completed", { threadId: thread.id, turn: turn("completed") });
}

function compact(thread: Thread): void {
  let late = () => {};
  ownTurn(thread, (about) => (late = shorten(about)));
  late();
}

/** Tells that the conversation gets shorter, in the way that the test chose. Gives what comes after the turn. */
function shorten(about: Fields): () => void {
  const chosen = existsSync(COMPACTS) ? readFileSync(COMPACTS, "utf8") : "start a, end a";
  const run = randomUUID();
  const tell = (steps: string) => {
    for (const [what, name] of steps.split(", ").map((step) => step.split(" "))) {
      const item = { type: "contextCompaction", id: `compact_${name}_${run}` };
      if (what === "start") notify("item/started", { ...about, item });
      if (what === "end") notify("item/completed", { ...about, item });
      if (what === "news") notify("thread/compacted", about);
    }
  };
  const [during = "", after = ""] = chosen.split(/(?:^|, )over, /);
  tell(during);
  return () => tell(after);
}

/** Turns that the program starts itself, as after a background command. See support/codex-stand-in.ts. */
async function obeyOwnTurns(thread: Thread): Promise<void> {
  let about: { threadId: string; turnId: string } | null = null;
  for (let step = 0; ; await new Promise((resolve) => setTimeout(resolve, 20).unref())) {
    const file = path.join(HOME, "stand-in-own-turns", String(step));
    if (!existsSync(file)) continue;
    step += 1;
    const { kind, text } = JSON.parse(readFileSync(file, "utf8")) as { kind: string; text?: string };
    about ??= { threadId: thread.id, turnId: randomUUID() };
    const turn = (status: string) => ({ id: about?.turnId, items: [], status, error: null });
    if (kind === "start") notify("turn/started", { threadId: thread.id, turn: turn("inProgress") });
    if (kind === "say") say(about, text ?? "");
    if (kind === "end") {
      notify("turn/completed", { threadId: thread.id, turn: turn("completed") });
      about = null;
    }
  }
}

/** One message that grows whenever the test adds to it, until the turn is stopped. See support/codex-stand-in.ts. */
async function sayWhatTheTestSays(thread: Thread, turn: Turn): Promise<void> {
  const about = { threadId: thread.id, turnId: turn.id };
  const itemId = `msg_${randomUUID()}`;
  notify("item/started", { ...about, item: { type: "agentMessage", id: itemId, text: "" } });
  let stopped = false;
  void turn.stopped.then(() => (stopped = true));
  for (let part = 0; !stopped; await new Promise((resolve) => setTimeout(resolve, 20))) {
    const file = path.join(HOME, "stand-in-say", String(part));
    if (!existsSync(file)) continue;
    notify("item/agentMessage/delta", { ...about, itemId, delta: readFileSync(file, "utf8") });
    part += 1;
  }
  thread.turn = null;
  notify("turn/completed", { threadId: thread.id, turn: shown(turn, "interrupted") });
}

/** Starts a command that goes on after the turn. The daemon only hears of it when it asks what runs. */
const LEAVE = "Leave running: ";

function startCommand(thread: Thread, command: string): [string, ChildProcessByStdio<null, Readable, Readable>] {
  const child = spawn("/bin/sh", ["-c", command], {
    cwd: thread.cwd,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  const processId = String(child.pid);
  processes.set(processId, child);
  child.on("close", () => processes.delete(processId));
  return [processId, child];
}

/** Asks first if the command writes a file, unless the daemon said never to ask. */
async function runCommand(thread: Thread, turn: Turn, command: string): Promise<"done" | "stopped"> {
  const about = { threadId: thread.id, turnId: turn.id };
  const item = {
    type: "commandExecution",
    id: `call_${randomUUID()}`,
    command,
    cwd: thread.cwd,
    status: "inProgress",
    aggregatedOutput: null as string | null,
    exitCode: null as number | null,
  };
  const end = (status: string) => notify("item/completed", { ...about, item: { ...item, status } });

  if (command.includes(">") && thread.approvalPolicy !== "never") {
    notify("item/started", { ...about, item });
    const params = { ...about, itemId: item.id, command, cwd: thread.cwd, reason: "It writes a file" };
    const answer = await Promise.race([
      ask("item/commandExecution/requestApproval", params),
      turn.stopped,
    ]);
    const decision = answer === "stopped" ? "cancel" : answer.decision;
    if (decision === "cancel") {
      end("declined");
      return "stopped";
    }
    if (decision !== "accept") {
      end("declined");
      return "done";
    }
  }

  const [processId, child] = startCommand(thread, command);
  const running = { ...item, processId };
  notify("item/started", { ...about, item: running });
  let output = "";
  child.stdout.on("data", (data) => (output += data));
  child.stderr.on("data", (data) => (output += data));
  const ended = new Promise<number>((resolve) => {
    child.on("close", (code) => resolve(code ?? -1));
  });
  const code = await Promise.race([ended, turn.stopped]);
  if (code === "stopped") {
    // The real program leaves the command running and calls it failed. The daemon has to end it.
    notify("item/completed", { ...about, item: { ...running, status: "failed" } });
    return "stopped";
  }
  const status = code === 0 ? "completed" : "failed";
  const result = { ...running, status, aggregatedOutput: output, exitCode: code };
  notify("item/completed", { ...about, item: result });
  return "done";
}

/** What a tool with a browser returns: a picture of this many bytes, hidden in the result. */
function showScreenshot(about: Fields, bytes: number): void {
  const url = `data:image/jpeg;base64,${"A".repeat(bytes)}`;
  const item = { type: "mcpToolCall", id: `call_${randomUUID()}`, server: "node_repl", tool: "js", arguments: {} };
  const result = { content: [], _meta: { "codex/toolSurface": { screenshot: { url } } } };
  notify("item/started", { ...about, item: { ...item, status: "inProgress" } });
  notify("item/completed", { ...about, item: { ...item, status: "completed", result, error: null } });
}

/** Changes the first line of a file. `wanted` is "/path/of/file | new line". */
function edit(about: Fields, wanted: string): void {
  const [file = "", line = ""] = wanted.split(" | ");
  const [before = "", ...others] = readFileSync(file, "utf8").split("\n");
  writeFileSync(file, [line, ...others].join("\n"));
  const diff = `@@ -1 +1 @@\n-${before}\n+${line}\n`;
  const changes = [{ path: file, kind: { type: "update", move_path: null }, diff }];
  const item = { type: "fileChange", id: `call_${randomUUID()}`, changes };
  notify("item/started", { ...about, item: { ...item, status: "inProgress" } });
  notify("item/completed", { ...about, item: { ...item, status: "completed" } });
}

/** An agent that Codex starts itself. */
function showChild(about: Fields): void {
  const item = {
    type: "subAgentActivity",
    id: `call_${randomUUID()}`,
    kind: "started",
    agentThreadId: "fixture-child",
    agentPath: "/root/fixture_child",
  };
  notify("item/started", { ...about, item });
  notify("item/completed", { ...about, item });
}

function say(about: Fields, text: string): void {
  const itemId = `msg_${randomUUID()}`;
  const item = { type: "agentMessage", id: itemId, text: "" };
  notify("item/started", { ...about, item });
  for (const delta of [text.slice(0, 6), text.slice(6)].filter(Boolean)) {
    notify("item/agentMessage/delta", { ...about, itemId, delta });
  }
  notify("item/completed", { ...about, item: { ...item, text } });
  const used = {
    totalTokens: 2,
    inputTokens: 1,
    cachedInputTokens: 0,
    outputTokens: 1,
    reasoningOutputTokens: 0,
  };
  const tokenUsage = { total: used, last: used, modelContextWindow: 200_000 };
  notify("thread/tokenUsage/updated", { ...about, tokenUsage });
}

async function receive(line: string): Promise<void> {
  const message = JSON.parse(line) as { id?: number; method?: string; params?: Fields; result?: Fields };
  const variables = Object.fromEntries(Object.entries(process.env).filter(([name]) => name.startsWith("TEST_")));
  const about = { pid: process.pid, workspaceId: process.env.PASEO_WORKSPACE_ID, variables };
  appendFileSync(LOG, `${JSON.stringify({ ...about, ...message })}\n`);
  const { id, method, params } = message;
  if (id === undefined) return;
  if (method === undefined) {
    asked.get(id)?.(message.result ?? {});
    asked.delete(id);
    return;
  }
  try {
    const answer = answers[method];
    if (!answer) throw new RpcError(METHOD_NOT_FOUND, `The stand-in does not know ${method}`);
    await obeyTest(method, params ?? {});
    send({ id, result: answer(params ?? {}) });
  } catch (error) {
    if (!(error instanceof RpcError)) throw error;
    send({ id, error: { code: error.code, message: error.message } });
  }
}

/** A test can keep the program from ending, until the daemon kills it. */
async function leave(code: number): Promise<void> {
  if (leaving) return;
  leaving = true;
  appendFileSync(LOG, `${JSON.stringify({ pid: process.pid, method: "exit" })}\n`);
  while (existsSync(path.join(HOME, "stand-in-hold", "exit"))) {
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
  process.exit(code);
}

let leaving = false;
if (process.argv.includes("--version")) {
  console.log(`codex-cli ${VERSION}`);
} else if (process.argv.includes("app-server")) {
  mkdirSync(HOME, { recursive: true });
  const lines = createInterface({ input: process.stdin });
  lines.on("line", (line) => void receive(line));
  lines.on("close", () => void leave(0));
  process.on("SIGTERM", () => void leave(143));
} else {
  console.error(`The stand-in does not know codex ${process.argv.slice(2).join(" ")}`);
  process.exit(2);
}
