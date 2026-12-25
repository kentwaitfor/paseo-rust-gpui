// Copies one of Claude Code's saved conversations up to a message, with Anthropic's Claude Agent
// SDK. The conversation itself stays as it is, and the copy is saved beside it.
//
// Usage: node fork.mjs <file of the conversation> <its id> <id of the last message to keep>
// Prints the id of the copy.
import { forkSession } from "@anthropic-ai/claude-agent-sdk";
import { appendFile, readFile } from "node:fs/promises";
import path from "node:path";

const print = console.log;
for (const level of ["log", "info", "debug"]) console[level] = console.error;

const [file, session, upToMessageId] = process.argv.slice(2);
const place = ({ sessionId }) => path.join(path.dirname(file), `${sessionId}.jsonl`);

function read(line) {
  try {
    const entry = JSON.parse(line);
    return typeof entry?.type === "string" ? [entry] : [];
  } catch {
    // The SDK leaves out a broken line too.
    return [];
  }
}

// By itself the SDK looks in the daemon's own folder for Claude Code, and an agent can have another.
const sessionStore = {
  async load(key) {
    try {
      return (await readFile(place(key), "utf8")).split("\n").flatMap(read);
    } catch (error) {
      if (error.code === "ENOENT") return null;
      throw error;
    }
  },
  async append(key, entries) {
    await appendFile(place(key), entries.map((entry) => `${JSON.stringify(entry)}\n`).join(""));
  },
};

try {
  print((await forkSession(session, { upToMessageId, sessionStore })).sessionId);
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
}
