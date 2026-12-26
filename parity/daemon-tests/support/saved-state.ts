// What a daemon wrote to its data folder. Paseo's tests use its own classes for this. Here the files are read directly,
// because both daemons have to use the same ones.
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export interface SavedAgent {
  title?: string | null;
  lastStatus: string;
  resumeOnStartup?: boolean;
  persistence?: { sessionId: string; metadata?: Record<string, unknown> } | null;
  provider?: string;
  config?: { model?: string | null } | null;
  /** Messages that the agent must not get any more, although they are still in its queue. */
  archivedQueueIds?: string[];
}

export interface SavedMessage {
  text: string;
  held: boolean;
  attachments: unknown[];
}

function savedAgentFile(paseoHome: string, agentId: string): string | undefined {
  const folder = path.join(paseoHome, "agents");
  if (!existsSync(folder)) return undefined;
  const file = readdirSync(folder, { recursive: true, encoding: "utf8" }).find(
    (name) => path.basename(name) === `${agentId}.json`,
  );
  return file && path.join(folder, file);
}

export function readSavedAgent(paseoHome: string, agentId: string): SavedAgent | undefined {
  const file = savedAgentFile(paseoHome, agentId);
  return file ? (JSON.parse(readFileSync(file, "utf8")) as SavedAgent) : undefined;
}

/** Only for a daemon that does not run. */
export function changeSavedAgent(paseoHome: string, agentId: string, changes: object): void {
  const file = savedAgentFile(paseoHome, agentId);
  if (!file) throw new Error(`No saved agent ${agentId}`);
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), ...changes }));
}

export function readSavedSubscriptions(paseoHome: string): { lastNotifiedTurnId: string | null }[] {
  const sql = "SELECT last_notified_turn_id AS lastNotifiedTurnId FROM agent_subscriptions ORDER BY created_at, id";
  return query(paseoHome, sql) as { lastNotifiedTurnId: string | null }[];
}

export function readSavedQueue(paseoHome: string, agentId: string): SavedMessage[] {
  const sql =
    "SELECT text_json, held, attachments_json FROM agent_message_queue_items WHERE recipient_id = ? ORDER BY seq";
  const rows = query(paseoHome, sql, agentId) as {
    text_json: string;
    held: number;
    attachments_json: string;
  }[];
  return rows.map((row) => ({
    text: JSON.parse(row.text_json) as string,
    held: row.held === 1,
    attachments: JSON.parse(row.attachments_json) as unknown[],
  }));
}

/** Leaves a message as a daemon does that dies while it hands the message to the provider. */
export function saveDispatchingMessage(paseoHome: string, agentId: string, id: string, text: string): void {
  const database = new DatabaseSync(path.join(paseoHome, "paseo.db"));
  try {
    const now = new Date().toISOString();
    database
      .prepare(
        "INSERT INTO agent_message_queue_recipients (recipient_id, next_seq) VALUES (?, 2) " +
          "ON CONFLICT (recipient_id) DO UPDATE SET next_seq = next_seq + 1",
      )
      .run(agentId);
    database
      .prepare(
        "INSERT INTO agent_message_queue_items (recipient_id, id_json, seq, enqueued_at, text_json, " +
          "attachments_json, unarchive, clear_pending_permissions, held, state, dispatch_attempted_at) " +
          "SELECT recipient_id, ?, next_seq - 1, ?, ?, '[]', 1, 0, 0, 'dispatching', ? " +
          "FROM agent_message_queue_recipients WHERE recipient_id = ?",
      )
      .run(JSON.stringify(id), now, JSON.stringify(text), now, agentId);
  } finally {
    database.close();
  }
}

/** Changes the database, also under a daemon that runs. */
export function changeDatabase(paseoHome: string, sql: string, ...values: (string | number | null)[]): void {
  const database = new DatabaseSync(path.join(paseoHome, "paseo.db"));
  try {
    database.prepare(sql).run(...values);
  } finally {
    database.close();
  }
}

function query(paseoHome: string, sql: string, ...values: string[]): unknown[] {
  const file = path.join(paseoHome, "paseo.db");
  if (!existsSync(file)) return [];
  const database = new DatabaseSync(file, { readOnly: true });
  try {
    return database.prepare(sql).all(...values);
  } finally {
    database.close();
  }
}

/** Leaves an agent as a daemon does that dies while it moves the agent to another provider. */
export function saveUnfinishedSwitch(paseoHome: string, agentId: string, record: SavedAgent, intent: object): void {
  const folder = path.join(paseoHome, "agents");
  const file = readdirSync(folder, { recursive: true, encoding: "utf8" }).find(
    (name) => path.basename(name) === `${agentId}.json`,
  );
  if (!file) throw new Error(`There is no saved agent ${agentId}`);
  writeFileSync(path.join(folder, file), JSON.stringify(record));
  const database = new DatabaseSync(path.join(paseoHome, "paseo.db"));
  try {
    const sql = "UPDATE timeline_scopes SET provider_switch = ? WHERE agent_id = ? AND subagent_id IS NULL";
    database.prepare(sql).run(JSON.stringify(intent), agentId);
  } finally {
    database.close();
  }
}
