// Takes the place of `opencode`, with only what `opencode serve` of version 2 needs to offer models and to answer
// prompts with a text. It calls no tool, asks for nothing, and forgets everything when it ends. What it says has the
// form of a recording of the real one.
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { text } from "node:stream/consumers";
import { replyTo } from "./replies.ts";

const VERSION = "2.6.7";
const NO_TOKENS = { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } };

interface Message {
  id: string;
  type: "user" | "assistant" | "idle";
  time: { created: number; completed?: number };
  [more: string]: unknown;
}

interface Session {
  id: string;
  title: unknown;
  directory: string;
  model: unknown;
  prompts: string[];
  messages: Message[];
  outcome?: "succeeded" | "failed";
  idle: number;
}

const models = ["gpt-5-nano", "big-pickle"].map((id) => ({
  id,
  providerID: "opencode",
  name: id,
  enabled: true,
  capabilities: { tools: true, input: ["text"], output: ["text"] },
  variants: [],
  time: { released: 1 },
  cost: [],
  status: "active",
  limit: { context: 200_000, output: 32_000 },
}));

// Paseo's tests ask for the mode "default". Version 2 has it only if the user has an agent with this name.
const agents = ["build", "default"].map((id) => ({ id, name: id, description: "", mode: "primary", hidden: false }));

const sessions = new Map<string, Session>();
const listeners = new Set<ServerResponse>();
let count = 0;
let sequence = 0;

const next = (kind: string) => `${kind}_${String(++count).padStart(4, "0")}`;

function tell(session: Session, type: string, data: object): void {
  const event = { id: next("evt"), type, created: Date.now(), data: { sessionID: session.id, ...data } };
  const durable = type.startsWith("session.execution.") ? { durable: { seq: ++sequence } } : {};
  for (const listener of listeners) listener.write(`data: ${JSON.stringify({ ...event, ...durable })}\n\n`);
}

function describe({ id, title, directory, model, outcome, idle }: Session): object {
  const time = { created: 1, updated: Date.now(), idle };
  return { id, agent: "build", title, model, cost: 0, tokens: NO_TOKENS, outcome, location: { directory }, time };
}

function end(session: Session, outcome: "succeeded" | "failed", about: { error?: object } = {}): void {
  session.outcome = outcome;
  session.idle = Math.max(Date.now(), session.idle + 1);
  session.messages.push({ id: next("msg"), type: "idle", outcome, ...about, time: { created: Date.now() } });
  tell(session, `session.execution.${outcome}`, about);
}

function answer(session: Session, prompt: string): void {
  tell(session, "session.execution.started", {});
  const model = (session.model as { id?: string } | undefined)?.id;
  if (model !== undefined && !models.some(({ id }) => id === model)) {
    end(session, "failed", { error: { type: "provider", message: `Model not found: ${model}` } });
    return;
  }
  const said = replyTo(prompt, session.prompts);
  session.prompts.push(prompt);
  const id = next("msg");
  const time = { created: Date.now(), completed: Date.now() };
  session.messages.push({ id, type: "assistant", content: [{ type: "text", text: said }], time });
  const place = { assistantMessageID: id, ordinal: 0 };
  tell(session, "session.text.started", place);
  tell(session, "session.text.delta", { ...place, delta: said });
  end(session, "succeeded");
}

/** `undefined` for an answer without a text. */
function answerTo(method: string, url: URL, body: Record<string, any>): object | undefined {
  const [, , kind, id = "", what] = url.pathname.split("/");
  const session = kind === "session" ? sessions.get(id) : undefined;
  switch (`${method} ${session ? `session/${what ?? ""}` : [kind, id].filter(Boolean).join("/")}`) {
    case "GET info":
      return { version: VERSION, pid: process.pid };
    case "GET config":
      return [{ type: "document" }, { type: "directory", path: process.cwd() }];
    case "GET plugin":
      return { data: [{ id: "paseo", state: { status: "active" } }] };
    case "GET provider":
      return { data: [{ id: "opencode", name: "OpenCode" }] };
    case "GET model":
      return { data: models };
    case "GET model/default":
      return { data: models[0] };
    case "GET agent":
      return { data: agents };
    case "GET session/active":
      return { data: {} };
    case "POST session": {
      const directory = body.location?.directory ?? process.cwd();
      const fresh: Session = {
        ...{ id: next("ses"), title: body.title, directory, model: body.model },
        ...{ prompts: [], messages: [], idle: 0 },
      };
      sessions.set(fresh.id, fresh);
      return { data: describe(fresh) };
    }
    case "GET session/":
      return session && { data: describe(session) };
    case "GET session/message": {
      const messages = session?.messages ?? [];
      return { data: url.searchParams.get("order") === "desc" ? messages.toReversed() : messages, cursor: {} };
    }
    case "POST session/model":
      if (session) session.model = body.model ?? body;
      return undefined;
    case "POST session/prompt": {
      const user = { id: next("msg"), text: body.text, metadata: body.metadata };
      session?.messages.push({ ...user, type: "user", time: { created: Date.now() } });
      setImmediate(() => session && answer(session, String(body.text ?? "")));
      return { data: { id: user.id } };
    }
    case "POST rpc/paseo.bridge":
      return { output: { features: { mcpTools: true } } };
    default:
      return method === "GET" ? { data: [], cursor: {} } : undefined;
  }
}

async function serve(request: IncomingMessage, response: ServerResponse): Promise<void> {
  const url = new URL(request.url ?? "/", "http://localhost");
  if (url.pathname === "/api/event") {
    response.writeHead(200, { "content-type": "text/event-stream" });
    response.write(`data: ${JSON.stringify({ type: "server.connected", data: {} })}\n\n`);
    listeners.add(response);
    response.on("close", () => listeners.delete(response));
    return;
  }
  const sent = await text(request);
  const said = answerTo(request.method ?? "GET", url, sent ? JSON.parse(sent) : {});
  response.writeHead(said === undefined ? 204 : 200, { "content-type": "application/json" });
  response.end(said === undefined ? undefined : JSON.stringify(said));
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
  console.error(`The tests have no stand-in for: opencode ${process.argv.slice(2).join(" ")}`);
  process.exit(1);
}
