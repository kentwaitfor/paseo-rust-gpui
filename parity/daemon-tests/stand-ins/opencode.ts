// Stands in for the `opencode` program, version 2. It speaks the part of the web server of `opencode serve` that the
// daemons use, as the real one did in recordings. It has no model and uses no network beyond this machine.
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { replyTo } from "./replies.ts";

type Fields = Record<string, unknown>;

const VERSION = "2.6.7";
const SESSIONS = path.join(os.homedir(), ".opencode-stand-in", "sessions.json");
const AGENTS = [
  { id: "build", name: "Build", description: "Makes changes", mode: "primary" },
  { id: "plan", name: "Plan", description: "Only plans", mode: "primary" },
  { id: "explore", name: "Explore", description: "Looks around", mode: "subagent" },
];
const model = (providerID: string, id: string, variants: string[]) => ({
  id,
  providerID,
  name: `${providerID} ${id}`,
  enabled: true,
  capabilities: { tools: true, input: ["text", "image"], output: ["text"] },
  variants: variants.map((variant) => ({ id: variant })),
  limit: { context: 100_000, output: 10_000 },
});
const MODELS = [
  model("stand-in", "small", []),
  model("stand-in", "thinks", ["low", "high"]),
  model("other", "small", []),
];
const USED = { input: 10, output: 5, reasoning: 1, cache: { read: 0, write: 0 } };
const UNUSED = { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } };
const COMMANDS = [{ name: "help", description: "Explains itself" }];
const SKILLS = [{ id: "greet", name: "greet", description: "Says hello" }];

interface Message extends Fields {
  id: string;
  type: string;
  text?: string;
}

interface Session {
  info: Fields & { id: string; time: Record<string, number> };
  messages: Message[];
}

/** They outlive the program, as those of the real one do. */
const sessions = new Map<string, Session>(
  existsSync(SESSIONS) ? (JSON.parse(readFileSync(SESSIONS, "utf8")) as [string, Session][]) : [],
);
const running = new Set<string>();
const listeners = new Set<ServerResponse>();
let sequence = Date.now();

function save(): void {
  mkdirSync(path.dirname(SESSIONS), { recursive: true });
  writeFileSync(SESSIONS, JSON.stringify([...sessions]));
}

/** Later than all times before, also within one millisecond. */
const now = () => (sequence = Math.max(sequence + 1, Date.now()));

function tell(session: Session, type: string, data: Fields = {}): void {
  const { id } = session.info;
  const durable = type.startsWith("session.execution.") && { durable: { aggregateID: id, seq: now(), version: 1 } };
  const event = { id: `evt_${randomUUID()}`, type, created: now(), ...durable, data: { sessionID: id, ...data } };
  for (const listener of listeners) listener.write(`data: ${JSON.stringify(event)}\n\n`);
}

/** One whole turn. "THINK" in the prompt, or a question to think about, lets it think first. */
function work(session: Session, prompt: string, reply: string): void {
  const { info, messages } = session;
  running.add(info.id);
  info.time.busy = info.time.updated = now();
  tell(session, "session.execution.started");
  const created = now();
  const content: { type: string; text: string }[] = [];
  const { id: usual, providerID } = MODELS[0]!;
  const answer: Message = {
    id: `msg_${randomUUID()}`,
    type: "assistant",
    agent: info.agent,
    model: info.model ?? { id: usual, providerID },
    time: { created },
    content,
    cost: 0,
    tokens: USED,
  };
  messages.push(answer);
  const say = (type: "text" | "reasoning", words: string[]) => {
    const part = { type, text: "" };
    content.push(part);
    const place = { assistantMessageID: answer.id, ordinal: 0 };
    tell(session, `session.${type}.started`, place);
    for (const delta of words) {
      part.text += delta;
      tell(session, `session.${type}.delta`, { ...place, delta });
    }
  };
  if (/\bthink\b/i.test(prompt)) say("reasoning", ["Two and two ", "make four."]);
  say("text", reply.split(/(?<= )/));
  answer.time = { created, completed: now() };
  running.delete(info.id);
  info.tokens = USED;
  info.outcome = "succeeded";
  info.time.idle = info.time.updated = now();
  messages.push({ id: `msg_${randomUUID()}`, type: "idle", outcome: "succeeded", time: { created: now() } });
  save();
  tell(session, "session.execution.succeeded");
}

function create(body: Fields): Session {
  const id = `ses_${randomUUID()}`;
  const info = {
    agent: "build",
    projectID: "project",
    ...body,
    id,
    cost: 0,
    tokens: UNUSED,
    time: { created: now(), updated: now() },
  };
  const session = { info, messages: [] };
  sessions.set(id, session);
  save();
  return session;
}

const NOT_FOUND = Symbol("There is no such session.");
const UNKNOWN = Symbol("The stand-in does not know this request.");

/** What a request about one session gets. `undefined` stands for an answer without a body. */
function about(session: Session, method: string, what: string, query: URLSearchParams, body: Fields): unknown {
  const text = String(body.text ?? "");
  const said = (more: Fields) => {
    const message = { id: `msg_${randomUUID()}`, type: "user", time: { created: now() }, text, ...more };
    const earlier = session.messages.filter(({ type }) => type === "user").map((before) => before.text ?? "");
    session.messages.push(message);
    return { message, earlier };
  };
  switch (`${method} ${what}`) {
    case "GET ":
      return { data: session.info };
    case "DELETE ":
      sessions.delete(session.info.id);
      save();
      return undefined;
    case "GET message": {
      const messages = query.get("order") === "asc" ? session.messages : session.messages.toReversed();
      const type = query.get("type");
      return { data: messages.filter((message) => !type || message.type === type), cursor: {} };
    }
    case "POST agent":
    case "POST model":
      Object.assign(session.info, body);
      save();
      return undefined;
    case "POST prompt": {
      const { message, earlier } = said({ metadata: body.metadata });
      setImmediate(() => work(session, text, replyTo(text, earlier)));
      return { data: { id: message.id } };
    }
    case "POST command":
      said({});
      setImmediate(() => work(session, text, `COMMAND ${String(body.name)}: ${text || "nothing"}`));
      return undefined;
    case "POST interrupt":
      return { interrupted: running.has(session.info.id) };
    case "PUT environment":
      return undefined;
    case "GET permission":
    case "GET form":
    case "GET inbox":
    case "GET instructions/entries":
      return { data: [] };
    default:
      return UNKNOWN;
  }
}


function answer(method: string, url: URL, body: Fields): unknown {
  const { pathname, searchParams: query } = url;
  const location = { directory: query.get("location[directory]") ?? os.homedir() };
  const own = /^\/api\/(?:experimental\/)?session\/(ses_[^/]+)\/?(.*)$/.exec(pathname);
  if (own) {
    const session = sessions.get(own[1]!);
    return session ? about(session, method, own[2]!, query, body) : NOT_FOUND;
  }
  switch (`${method} ${pathname}`) {
    case "GET /api/info":
      return { version: VERSION, pid: process.pid };
    case "GET /api/config":
      return [{ type: "document" }];
    case "GET /api/plugin":
      return { location, data: [{ id: "paseo", source: { type: "builtin" }, features: {}, state: { status: "active" } }] };
    case "GET /api/provider":
      return { location, data: [...new Set(MODELS.map(({ providerID }) => providerID))].map((id) => ({ id, name: id })) };
    case "GET /api/model":
      return { location, data: MODELS };
    case "GET /api/model/default":
      return { location, data: MODELS[0] };
    case "GET /api/agent":
      return { location, data: AGENTS };
    case "GET /api/command":
      return { location, data: COMMANDS };
    case "GET /api/skill":
      return { location, data: SKILLS };
    case "GET /api/session/active":
      return { data: Object.fromEntries([...running].map((id) => [id, { type: "running" }])) };
    case "GET /api/session": {
      const parent = query.get("parentID");
      const found = [...sessions.values()].filter(({ info }) => !parent || info.parentID === parent);
      return { data: found.map(({ info }) => info), cursor: {} };
    }
    case "POST /api/session":
      return { data: create(body).info };
    case "POST /api/rpc/paseo.bridge/bind":
      return { output: { features: { mcpTools: true } } };
    case "POST /api/rpc/paseo.bridge/unbind":
    case "POST /api/rpc/paseo.bridge/refresh":
      return { output: {} };
    case "GET /api/shell":
      return { location, data: [] };
    default:
      return UNKNOWN;
  }
}

async function serve(request: IncomingMessage, response: ServerResponse): Promise<void> {
  const secret = Buffer.from(`opencode:${process.env.OPENCODE_PASSWORD}`).toString("base64");
  if (request.headers.authorization !== `Basic ${secret}`) {
    response.writeHead(401).end();
    return;
  }
  const url = new URL(request.url ?? "/", "http://127.0.0.1");
  if (url.pathname === "/api/event") {
    response.writeHead(200, { "content-type": "text/event-stream" });
    const hello = { id: "evt_hello", type: "server.connected", created: now(), data: {} };
    response.write(`data: ${JSON.stringify(hello)}\n\n`);
    listeners.add(response);
    response.on("close", () => listeners.delete(response));
    return;
  }
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(chunk as Buffer);
  const text = Buffer.concat(chunks).toString();
  const found = answer(request.method ?? "GET", url, text ? (JSON.parse(text) as Fields) : {});
  if (found === undefined) {
    response.writeHead(204).end();
    return;
  }
  const statuses = new Map<unknown, number>([[NOT_FOUND, 404], [UNKNOWN, 501]]);
  const problem = typeof found === "symbol" && { _tag: found === NOT_FOUND ? "SessionNotFoundError" : "Unknown", message: found.description };
  response.writeHead(statuses.get(found) ?? 200, { "content-type": "application/json" });
  response.end(JSON.stringify(problem || found));
}

if (process.argv.includes("--version")) {
  console.log(VERSION);
} else if (process.argv[2] === "serve") {
  const server = createServer((request, response) => void serve(request, response));
  server.listen(0, "127.0.0.1", () => {
    console.log(`opencode server listening on http://127.0.0.1:${(server.address() as AddressInfo).port}`);
  });
  process.on("SIGTERM", () => process.exit(0));
} else {
  console.error(`The stand-in for opencode does not know: ${process.argv.slice(2).join(" ")}`);
  process.exit(2);
}
