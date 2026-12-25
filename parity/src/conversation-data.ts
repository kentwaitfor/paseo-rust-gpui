/**
 * Makes a Paseo home with one agent that has a long conversation, for long-conversations.ts.
 *
 *   npm run conversation-data -- --rows 10000 --out <new folder>
 *
 * The original daemon makes the home and the agent. Its own storage code then adds the rows, so that every
 * index and counter is what the daemon would have written. The text is invented, and the same on each run.
 */
import { mkdir, rename, stat } from "node:fs/promises";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { parseArgs } from "node:util";
import { pathToFileURL } from "node:url";
import { originalDaemon } from "./daemon.ts";
import { save } from "./speed-parts.ts";
import { World } from "./world.ts";

/** The home names its own place, so each run has to put it back exactly there. */
export const LABEL = "long-conversation";
/** How the saved folder describes itself. */
export interface Conversation {
  agentId: string;
  rows: number;
  lastTurnRows: number;
  megabytes: number;
}
export const describedIn = (folder: string): string => path.join(folder, "conversation.json");

const SEED = 14_391;
/** Rows that are saved together. */
const BATCH = 250;
/** Of all rows, those in the last turn. */
const LAST_TURN = 0.25;
/** Rows of the other turns, from the shortest to the longest. */
const TURN = [20, 100] as const;
/** Characters that a tool call prints. The limit for a whole tool call is 64 K. */
const OUTPUT = [2_000, 43_000] as const;
/** In a turn, one in so many rows is a message of the agent. */
const MESSAGE_EVERY = 30;
const FIRST_AT = Date.parse("2026-01-01T00:00:00Z");

const SYLLABLES = "ba ce di fo gu ha ki lo mu ne pa ri so tu ve wa xi yo za el or an us".split(" ");

interface Row {
  item: Record<string, unknown>;
  timestamp: string;
  provider: string;
  turnId: string;
}

/** A small generator of random numbers that always gives the same ones (mulberry32). */
function numbers(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
}

/** The rows of a conversation, one after the other, `count` in all. */
export function* conversation(count: number): Generator<Row> {
  const random = numbers(SEED);
  const between = ([from, to]: readonly [number, number]) => from + Math.floor(random() * (to - from + 1));
  const pick = <T>(all: readonly T[]) => all[Math.floor(random() * all.length)] as T;
  const words = Array.from({ length: 4_000 }, () =>
    Array.from({ length: between([1, 4]) }, () => pick(SYLLABLES)).join(""),
  );
  const text = (length: number): string => {
    const lines: string[] = [];
    for (let size = 0; size < length; ) {
      const line = `${" ".repeat(between([0, 3]) * 2)}${Array.from({ length: between([3, 14]) }, () => pick(words)).join(" ")} ${between([0, 9_999])}`;
      lines.push(line);
      size += line.length + 1;
    }
    return lines.join("\n").slice(0, length).trimEnd();
  };
  const tool = (id: string) => {
    const file = `src/${pick(words)}/${pick(words)}.ts`;
    const call = { type: "tool_call", callId: id, status: "completed", error: null };
    const output = text(between(OUTPUT));
    return random() < 0.5
      ? { ...call, name: "Bash", detail: { type: "shell", command: `run ${file}`, output, exitCode: 0 } }
      : { ...call, name: "Read", detail: { type: "read", filePath: file, content: output } };
  };

  const last = lastTurnRows(count);
  let made = 0;
  for (let turn = 1; made < count; turn++) {
    const before = count - last - made;
    // A rest that is too short for a turn of its own joins this one.
    const wanted = between(TURN);
    const size = before === 0 ? last : before - wanted < TURN[0] ? before : wanted;
    for (let at = 0; at < size; at++) {
      const id = `turn-${turn}-${at}`;
      let item: Record<string, unknown>;
      if (at === 0) item = { type: "user_message", text: text(between([40, 1_500])), messageId: id, clientMessageId: id };
      else if (at === size - 1 || at % MESSAGE_EVERY === 0) item = { type: "assistant_message", text: text(between([200, 4_000])), messageId: id };
      else item = tool(id);
      yield { item, timestamp: new Date(FIRST_AT + made * 1_000).toISOString(), provider: "mock", turnId: `turn-${turn}` };
      made += 1;
    }
  }
}

export const lastTurnRows = (count: number): number => Math.floor(count * LAST_TURN);

/** The storage code of the original. The package does not offer it to others, so it has no types here. */
async function originalStorage() {
  const load = (file: string): Promise<any> =>
    import(pathToFileURL(path.join(originalDaemon().cwd, "dist/server/server", file)).href);
  const [{ openDaemonDatabase }, { SqliteTimelineBackend, timelineSchema }, { limitAgentTimelineItemContent }] =
    await Promise.all([
      load("database/index.js"),
      load("agent/timeline/internal/sqlite-backend.js"),
      load("agent/agent-timeline-content.js"),
    ]);
  return { openDaemonDatabase, SqliteTimelineBackend, timelineSchema, limitAgentTimelineItemContent };
}

async function make(rows: number, folder: string): Promise<Conversation> {
  await mkdir(folder);
  const world = await World.create(originalDaemon(), LABEL);
  let agentId: string;
  try {
    const client = world.client({}, world.daemon.url);
    await client.connect();
    const workspaceId = (await client.openProject(world.repo)).workspace?.id;
    if (!workspaceId) throw new Error("No workspace was opened");
    const agent = await client.createAgent({
      provider: "mock",
      cwd: world.repo,
      workspaceId,
      title: "Long conversation",
      modeId: "load-test",
      model: "e2e-fast-stream",
    });
    agentId = agent.id;
  } finally {
    await world.dispose();
  }

  const file = path.join(world.root, "home", ".paseo", "paseo.db");
  const storage = await originalStorage();
  const database = storage.openDaemonDatabase({ path: file, modules: [storage.timelineSchema], logger: console });
  try {
    const conversations = new storage.SqliteTimelineBackend(database);
    const scope = { agentId };
    if (conversations.head(scope)?.size !== 0) throw new Error("The new agent already has a conversation");
    let batch: Row[] = [];
    const flush = () => {
      conversations.append(scope, batch);
      batch = [];
    };
    for (const row of conversation(rows)) {
      if (storage.limitAgentTimelineItemContent(row.item) !== row.item) throw new Error("A row is over Paseo's limit");
      if (batch.push(row) === BATCH) flush();
    }
    if (batch.length > 0) flush();
  } finally {
    database.close();
  }
  const about = { agentId, ...inspect(file, agentId, rows) };
  await rename(world.root, path.join(folder, "world"));
  await save(describedIn(folder), about);
  return about;
}

/** Looks at the finished file without Paseo's code. */
function inspect(file: string, agentId: string, rows: number): Omit<Conversation, "agentId"> {
  const sql = new DatabaseSync(file);
  try {
    const one = (query: string, ...values: (string | number)[]) =>
      Object.values(sql.prepare(query).get(...values) ?? {}).map(Number);
    sql.exec("PRAGMA wal_checkpoint(TRUNCATE)");
    const [scope = 0, active, next, end] = one(
      "SELECT id, active_count, next_seq, active_max_seq_end FROM timeline_scopes WHERE agent_id = ?",
      agentId,
    );
    const [count, size = 0] = one("SELECT COUNT(*), SUM(LENGTH(row)) FROM timeline_rows WHERE scope_id = ?", scope);
    const [lastTurn = 0] = one(
      "SELECT COUNT(*) FROM timeline_rows WHERE scope_id = ? AND turn_id = " +
        "(SELECT turn_id FROM timeline_rows WHERE scope_id = ? ORDER BY seq_start DESC LIMIT 1)",
      scope,
      scope,
    );
    if (active !== rows || count !== rows || end !== rows || next !== rows + 1) throw new Error("Rows are missing");
    if (lastTurn !== lastTurnRows(rows)) throw new Error("The last turn has the wrong length");
    if (sql.prepare("PRAGMA quick_check").get()?.quick_check !== "ok") throw new Error("The database is damaged");
    return { rows, lastTurnRows: lastTurn, megabytes: Math.round(size / 1e5) / 10 };
  } finally {
    sql.close();
  }
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  const { values } = parseArgs({ options: { rows: { type: "string" }, out: { type: "string" } } });
  const rows = Number(values.rows);
  if (!Number.isInteger(rows) || rows < 200) throw new Error("--rows takes a whole number from 200");
  if (!values.out) throw new Error("--out takes a new folder");
  const about = await make(rows, path.resolve(values.out));
  console.log(about, `${Math.round((await stat(path.join(values.out, "world", "home", ".paseo", "paseo.db"))).size / 1e6)} MB on disk`);
}
