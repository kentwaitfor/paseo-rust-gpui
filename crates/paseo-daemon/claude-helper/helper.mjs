// Runs Anthropic's Claude Agent SDK for the daemon. All conversations share one helper, as they share
// one process in Paseo.
//
// It only passes things on, one JSON message a line, and knows none of Paseo's rules:
//   in:  {id, conversation, command, ...}, with a command from `commands` below. "open" begins a
//        conversation under a number that the daemon chose, and "close" ends it
//   out: {reply: id, ok: true, result} | {reply: id, ok: false, error}
//        {conversation, event: "started" | "wrote" | "message" | "asked" | "withdrawn" | "thinks" |
//        "stops" | "finished", ...}
// If Claude Code cannot be opened, "finished" comes before the reply.
// The end of stdin ends all conversations.
import { query } from "@anthropic-ai/claude-agent-sdk";
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { request as ask } from "node:http";
import { createInterface } from "node:readline";

// stdout belongs to the protocol. Anything that a dependency logs goes to stderr.
const writeLine = process.stdout.write.bind(process.stdout);
for (const level of ["log", "info", "debug"]) console[level] = console.error;

// A JavaScript string can hold half of a character, which Rust's JSON parser refuses. One bad
// character must not lose a whole message.
const wellFormed = (_key, value) => (typeof value === "string" ? value.toWellFormed() : value);
const send = (message) => writeLine(`${JSON.stringify(message, wellFormed)}\n`);
const describe = (error) => (error instanceof Error ? error.message : String(error));

/** The SDK reads the user's messages from here while the conversation is open. */
function messageQueue() {
  const waiting = [];
  let wake = null;
  let ended = false;
  return {
    push(message) {
      waiting.push(message);
      wake?.();
    },
    end() {
      ended = true;
      wake?.();
    },
    async *[Symbol.asyncIterator]() {
      while (true) {
        if (waiting.length > 0) yield waiting.shift();
        else if (ended) return;
        else await new Promise((resolve) => (wake = resolve));
      }
    },
  };
}

const LONGEST_WORDS = 4000;

/** Posts one message to the daemon's tools, and resolves with the messages that come back. A tool may take long. */
const post = ({ url, headers }, message) =>
  new Promise((resolve, reject) => {
    const type = { "content-type": "application/json", accept: "application/json, text/event-stream" };
    const posted = ask(url, { method: "POST", headers: { ...headers, ...type } }, async (response) => {
      try {
        const lines = (await response.setEncoding("utf8").toArray()).join("").split("\n");
        if (response.statusCode >= 400) throw new Error(`The daemon answered ${response.statusCode}`);
        const data = lines.filter((line) => line.startsWith("data: ") && line !== "data: ");
        resolve(data.map((line) => JSON.parse(line.slice("data: ".length))));
      } catch (error) {
        reject(error);
      }
    });
    posted.on("error", reject).end(JSON.stringify(message));
  });

/**
 * Offers the daemon's own tools as a server inside this process, as Paseo does. Every version of Claude Code takes such a
 * server, and other programs cannot see its key.
 */
const inThisProcess = ({ name, ...daemon }) => ({
  type: "sdk",
  name,
  instance: {
    async connect(transport) {
      const log = (error) => console.error(describe(error));
      const pass = async (message) => {
        const replies = await post(daemon, message).catch((error) => {
          log(error);
          // A notification has no id, and nobody waits for an answer.
          if (message.id === undefined) return [];
          return [{ jsonrpc: "2.0", id: message.id, error: { code: -32603, message: describe(error) } }];
        });
        for (const reply of replies) await transport.send(reply);
      };
      // The conversation can end while a tool works.
      transport.onmessage = (message) => void pass(message).catch(log);
      await transport.start();
    },
    async close() {},
  },
});

const withOwnTools = (servers) =>
  Object.fromEntries(
    Object.entries(servers).map(([name, server]) => [
      name,
      server.type === "sdk" ? inThisProcess(server) : server,
    ]),
  );

/** One conversation with everything that belongs to it. None of them sees anything of another one. */
class Conversation {
  #number;
  #messages = messageQueue();
  #requests = new Map();
  #query = null;
  /** The end of what Claude Code wrote for people. */
  #words = "";
  #isOver = false;

  constructor(number) {
    this.#number = number;
  }

  #tell(event, details) {
    send({ conversation: this.#number, event, ...details });
  }

  #canUseTool(tool, input, { signal, ...options }) {
    const request = `permission-${randomUUID()}`;
    return new Promise((resolve, reject) => {
      const settle = (finish) => (value) => {
        signal.removeEventListener("abort", withdraw);
        this.#requests.delete(request);
        finish(value);
      };
      const withdraw = () => {
        settle(reject)(new Error("Permission request aborted"));
        this.#tell("withdrawn", { request });
      };
      this.#requests.set(request, {
        answer: settle(resolve),
        cancel: () => settle(reject)(new Error("Permission request canceled")),
      });
      this.#tell("asked", { request, tool, input, options });
      if (signal.aborted) withdraw();
      else signal.addEventListener("abort", withdraw, { once: true });
    });
  }

  /** Says how hard one of Claude's own helpers thinks. Only a hook hears of it, and it changes nothing. */
  #watchEffort = {
    hooks: [
      async ({ agent_id: helper, effort }) => {
        if (helper && effort?.level) this.#tell("thinks", { helper, effort: effort.level });
        return {};
      },
    ],
  };

  /** Says what Claude Code will wake up for at the end of a turn. An older one does not tell. */
  #watchTimers = {
    hooks: [
      async ({ session_crons: timers }) => {
        this.#tell("stops", { timers: timers ? timers.length : null });
        return {};
      },
    ],
  };

  /** Starts Claude Code with the arguments that the user's own command has. */
  #start(own, { command, args, cwd, env, signal }) {
    // It leads a group of its own, so that the daemon can end it with all that it started.
    const program = spawn(command, [...own, ...args], { cwd, env, signal, stdio: "pipe", detached: true });
    if (program.pid) this.#tell("started", { process: program.pid });
    program.stderr.setEncoding("utf8").on("data", (text) => {
      this.#tell("wrote", { text });
      this.#words = `${this.#words}${text}`.slice(-LONGEST_WORDS);
    });
    return program;
  }

  #finish(error) {
    this.#isOver = true;
    this.#tell("finished", { error, words: this.#words });
  }

  async #passOn() {
    let error = null;
    try {
      for await (const message of this.#query) this.#tell("message", { message });
    } catch (reason) {
      error = describe(reason);
    }
    this.#finish(error);
  }

  async open({ options, flags, arguments: own, environment }) {
    this.#query = query({
      prompt: this.#messages,
      options: {
        ...options,
        ...(options.mcpServers ? { mcpServers: withOwnTools(options.mcpServers) } : {}),
        canUseTool: (...asked) => this.#canUseTool(...asked),
        hooks: {
          PreToolUse: [this.#watchEffort],
          PostToolUse: [this.#watchEffort],
          SubagentStop: [this.#watchEffort],
          Stop: [this.#watchTimers],
        },
        env: { ...process.env, ...environment },
        spawnClaudeCodeProcess: (launch) => this.#start(own, launch),
      },
    });
    try {
      await this.#query.initializationResult();
      if (flags) await this.#query.applyFlagSettings(flags);
    } catch (reason) {
      this.#query.close();
      // The SDK adds what the program wrote for people, which the daemon gets by itself.
      const error = describe(reason).replace(/^(Claude Code process .*?)\. stderr: .*$/s, "$1");
      this.#finish(error);
      throw new Error(error);
    }
    void this.#passOn();
  }

  prompt({ uuid, content, priority }) {
    this.#messages.push({
      type: "user",
      message: { role: "user", content },
      parent_tool_use_id: null,
      uuid,
      ...(priority ? { priority } : {}),
    });
  }

  permission({ request, reply }) {
    const waiting = this.#requests.get(request);
    if (!waiting) throw new Error("That permission request is no longer waiting");
    waiting.answer(reply);
  }

  async interrupt({ unread }) {
    for (const { cancel } of this.#requests.values()) cancel();
    // The SDK has this, but does not list it among its types. Claude may have read one meanwhile.
    for (const uuid of unread) {
      await this.#query.cancelAsyncMessage?.(uuid)?.catch((error) => console.error(describe(error)));
    }
    return this.#query.interrupt();
  }

  async stopTask({ task }) {
    try {
      await this.#query.stopTask(task);
    } catch (error) {
      // If Claude Code ended, the daemon hears that the work is over from "finished", which comes at the same moment.
      await new Promise(setImmediate);
      if (!this.#isOver) throw error;
    }
  }

  get query() {
    return this.#query;
  }

  /** Claude Code gets a moment to save the conversation. */
  close() {
    this.#messages.end();
    this.#query?.close();
  }
}

/** Those that are open, by their number. */
const conversations = new Map();

const commands = {
  prompt: (conversation, details) => conversation.prompt(details),
  permission: (conversation, details) => conversation.permission(details),
  interrupt: (conversation, details) => conversation.interrupt(details),
  stop_task: (conversation, details) => conversation.stopTask(details),
  rewind_files: ({ query }, { message }) => query.rewindFiles(message, { dryRun: false }),
  commands: ({ query }) => query.supportedCommands(),
  set_mode: ({ query }, { mode }) => query.setPermissionMode(mode),
  set_model: ({ query }, { model }) => query.setModel(model ?? undefined),
  set_flags: ({ query }, { flags }) => query.applyFlagSettings(flags),
};

/** Opens or closes a conversation, or has it do something. */
function run(number, command, details) {
  if (command === "open") {
    if (conversations.has(number)) throw new Error("The conversation is already open");
    const opened = new Conversation(number);
    conversations.set(number, opened);
    return opened.open(details);
  }
  const conversation = conversations.get(number);
  if (command === "close") {
    conversations.delete(number);
    return conversation?.close();
  }
  if (!Object.hasOwn(commands, command)) throw new Error(`Unknown command: ${command}`);
  if (!conversation) throw new Error("No conversation is open");
  return commands[command](conversation, details);
}

async function obey(line) {
  const { id, conversation, command, ...details } = JSON.parse(line);
  try {
    send({ reply: id, ok: true, result: (await run(conversation, command, details)) ?? null });
  } catch (error) {
    send({ reply: id, ok: false, error: describe(error) });
  }
}

const input = createInterface({ input: process.stdin, crlfDelay: Infinity });
input.on("line", (line) => void obey(line));
input.on("close", () => {
  for (const conversation of conversations.values()) conversation.close();
  setTimeout(() => process.exit(0), 500);
});
