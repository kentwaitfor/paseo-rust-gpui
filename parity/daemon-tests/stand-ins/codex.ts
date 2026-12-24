// Stands in for the `codex` program. It speaks the part of `codex app-server` that the daemons use:
// JSON-RPC over stdin and stdout, one message a line. It has no model and uses no network.
import { randomUUID } from "node:crypto";
import { appendFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { replyTo } from "./replies.ts";

type Fields = Record<string, unknown>;

const VERSION = "0.180.0";
const LOG = path.join(os.homedir(), "codex-stand-in.jsonl");
const METHOD_NOT_FOUND = -32601;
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

const threads = new Set<string>();

function send(message: Fields): void {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

function notify(method: string, params: Fields): void {
  send({ method, params });
}

const answers: Record<string, (params: Fields) => Fields> = {
  initialize: () => ({ userAgent: `codex_cli_rs/${VERSION}` }),
  "model/list": () => ({ data: MODELS, nextCursor: null }),
  "config/read": () => ({ config: {} }),
  "collaborationMode/list": () => ({ data: [] }),
  "skills/list": () => ({ data: [] }),
  "thread/loaded/list": () => ({ data: [...threads] }),
  "thread/start": () => {
    const id = randomUUID();
    threads.add(id);
    return { thread: { id } };
  },
  "turn/start": (params) => {
    const threadId = String(params.threadId);
    if (!threads.has(threadId)) throw new RpcError(-32600, `thread not found: ${threadId}`);
    const turn = { id: randomUUID(), items: [], status: "inProgress", error: null };
    setImmediate(play, threadId, turn, promptOf(params));
    return { turn };
  },
};

function promptOf(params: Fields): string {
  const input = params.input as Array<{ type: string; text?: string }>;
  return input.map((part) => (part.type === "text" ? (part.text ?? "") : "")).join("");
}

function play(threadId: string, turn: Fields, prompt: string): void {
  const turnId = turn.id;
  const text = replyTo(prompt);
  const itemId = `msg_${randomUUID()}`;
  const item = { type: "agentMessage", id: itemId, text: "" };
  notify("turn/started", { threadId, turn });
  notify("item/started", { threadId, turnId, item });
  for (const delta of [text.slice(0, 6), text.slice(6)].filter(Boolean)) {
    notify("item/agentMessage/delta", { threadId, turnId, itemId, delta });
  }
  notify("item/completed", { threadId, turnId, item: { ...item, text } });
  const used = {
    totalTokens: 2,
    inputTokens: 1,
    cachedInputTokens: 0,
    outputTokens: 1,
    reasoningOutputTokens: 0,
  };
  const tokenUsage = { total: used, last: used, modelContextWindow: 200_000 };
  notify("thread/tokenUsage/updated", { threadId, turnId, tokenUsage });
  notify("turn/completed", { threadId, turn: { ...turn, status: "completed" } });
}

function receive(line: string): void {
  appendFileSync(LOG, `${line}\n`);
  const { id, method, params } = JSON.parse(line) as { id?: number; method?: string; params?: Fields };
  if (id === undefined || method === undefined) return;
  try {
    const answer = answers[method];
    if (!answer) throw new RpcError(METHOD_NOT_FOUND, `The stand-in does not know ${method}`);
    send({ id, result: answer(params ?? {}) });
  } catch (error) {
    if (!(error instanceof RpcError)) throw error;
    send({ id, error: { code: error.code, message: error.message } });
  }
}

const [command] = process.argv.slice(2).filter((argument) => !argument.startsWith("-c"));
if (process.argv.includes("--version")) {
  console.log(`codex-cli ${VERSION}`);
} else if (process.argv.includes("app-server")) {
  const lines = createInterface({ input: process.stdin });
  lines.on("line", receive);
  lines.on("close", () => process.exit(0));
} else {
  console.error(`The stand-in does not know codex ${command ?? ""}`);
  process.exit(2);
}
