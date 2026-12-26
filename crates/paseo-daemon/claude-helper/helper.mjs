// Runs Anthropic's Claude Agent SDK for the daemon. One helper has one conversation.
//
// It only passes things on, one JSON message a line, and knows none of Paseo's rules:
//   in:  {id, command, ...}, with a command from `commands` below
//   out: {reply: id, ok: true, result} | {reply: id, ok: false, error}
//        {event: "message" | "asked" | "withdrawn" | "thinks" | "stops" | "finished", ...}
// If Claude Code cannot be opened, "finished" comes before the reply.
// The end of stdin ends the conversation.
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
const messages = messageQueue();
const requests = new Map();
let conversation = null;
/** The end of what Claude Code wrote for people. */
let words = "";

function canUseTool(tool, input, { signal, ...options }) {
  const request = `permission-${randomUUID()}`;
  return new Promise((resolve, reject) => {
    const settle = (finish) => (value) => {
      signal.removeEventListener("abort", withdraw);
      requests.delete(request);
      finish(value);
    };
    const withdraw = () => {
      settle(reject)(new Error("Permission request aborted"));
      send({ event: "withdrawn", request });
    };
    requests.set(request, {
      answer: settle(resolve),
      cancel: () => settle(reject)(new Error("Permission request canceled")),
    });
    send({ event: "asked", request, tool, input, options });
    if (signal.aborted) withdraw();
    else signal.addEventListener("abort", withdraw, { once: true });
  });
}

/** Says how hard one of Claude's own helpers thinks. Only a hook hears of it, and it changes nothing. */
const watchEffort = {
  hooks: [
    async ({ agent_id: helper, effort }) => {
      if (helper && effort?.level) send({ event: "thinks", helper, effort: effort.level });
      return {};
    },
  ],
};

/** Says what Claude Code will wake up for at the end of a turn. An older one does not tell. */
const watchTimers = {
  hooks: [
    async ({ session_crons: timers }) => {
      send({ event: "stops", timers: timers ? timers.length : null });
      return {};
    },
  ],
};

let isOver = false;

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

async function passOn() {
  let error = null;
  try {
    for await (const message of conversation) send({ event: "message", message });
  } catch (reason) {
    error = describe(reason);
  }
  isOver = true;
  send({ event: "finished", error, words });
}

function keepWords(text) {
  console.error(text.trimEnd());
  words = `${words}${text}`.slice(-LONGEST_WORDS);
}

/** Starts Claude Code with the arguments that the user's own command has. */
const startWith =
  (own) =>
  ({ command, args, cwd, env, signal }) => {
    const program = spawn(command, [...own, ...args], { cwd, env, signal, stdio: "pipe" });
    program.stderr.setEncoding("utf8").on("data", keepWords);
    return program;
  };

const commands = {
  async open({ options, flags, arguments: own, environment }) {
    if (conversation) throw new Error("The conversation is already open");
    conversation = query({
      prompt: messages,
      options: {
        ...options,
        ...(options.mcpServers ? { mcpServers: withOwnTools(options.mcpServers) } : {}),
        canUseTool,
        hooks: {
          PreToolUse: [watchEffort],
          PostToolUse: [watchEffort],
          SubagentStop: [watchEffort],
          Stop: [watchTimers],
        },
        env: { ...process.env, ...environment },
        ...(own.length > 0 ? { spawnClaudeCodeProcess: startWith(own) } : { stderr: keepWords }),
      },
    });
    try {
      await conversation.initializationResult();
      if (flags) await conversation.applyFlagSettings(flags);
    } catch (reason) {
      conversation.close();
      // The SDK adds what the program wrote for people, which the daemon gets by itself.
      const error = describe(reason).replace(/^(Claude Code process .*?)\. stderr: .*$/s, "$1");
      send({ event: "finished", error, words });
      throw new Error(error);
    }
    void passOn();
  },
  prompt({ uuid, content, priority }) {
    messages.push({
      type: "user",
      message: { role: "user", content },
      parent_tool_use_id: null,
      uuid,
      ...(priority ? { priority } : {}),
    });
  },
  permission({ request, reply }) {
    const waiting = requests.get(request);
    if (!waiting) throw new Error("That permission request is no longer waiting");
    waiting.answer(reply);
  },
  async interrupt({ unread }) {
    for (const { cancel } of requests.values()) cancel();
    // The SDK has this, but does not list it among its types. Claude may have read one meanwhile.
    for (const uuid of unread) {
      await conversation.cancelAsyncMessage?.(uuid)?.catch((error) => console.error(describe(error)));
    }
    return conversation.interrupt();
  },
  async stop_task({ task }) {
    try {
      await conversation.stopTask(task);
    } catch (error) {
      // If Claude Code ended, the daemon hears that the work is over from "finished", which comes at the same moment.
      await new Promise(setImmediate);
      if (!isOver) throw error;
    }
  },
  rewind_files: ({ message }) => conversation.rewindFiles(message, { dryRun: false }),
  commands: () => conversation.supportedCommands(),
  set_mode: ({ mode }) => conversation.setPermissionMode(mode),
  set_model: ({ model }) => conversation.setModel(model ?? undefined),
  set_flags: ({ flags }) => conversation.applyFlagSettings(flags),
};

async function obey(line) {
  const { id, command, ...details } = JSON.parse(line);
  try {
    if (!Object.hasOwn(commands, command)) throw new Error(`Unknown command: ${command}`);
    if (!conversation && command !== "open") throw new Error("No conversation is open");
    send({ reply: id, ok: true, result: (await commands[command](details)) ?? null });
  } catch (error) {
    send({ reply: id, ok: false, error: describe(error) });
  }
}

const input = createInterface({ input: process.stdin, crlfDelay: Infinity });
input.on("line", (line) => void obey(line));
input.on("close", () => {
  messages.end();
  conversation?.close();
  // Claude Code gets a moment to save the conversation.
  setTimeout(() => process.exit(0), 500);
});
