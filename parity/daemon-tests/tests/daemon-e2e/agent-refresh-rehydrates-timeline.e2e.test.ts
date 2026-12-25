// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/agent-refresh-rehydrates-timeline.e2e.test.ts.
// Only the setup was changed. The test of an archived agent is not here, because it needs a provider of its own
// inside the daemon.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { appendFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { claudeProjectDirSync } from "../../support/claude-project-dir.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

const PROVIDER_ID = "claude-real";
const SESSION_ID = "0d9f3c1b-7a52-4e86-b1c4-5e2f8a6d7b90";

interface ClaudeJsonlEntry {
  type: "user" | "assistant";
  uuid?: string;
  sessionId: string;
  cwd: string;
  message: { role: "user" | "assistant"; content: string };
}

function userEntry(cwd: string, content: string, uuid: string): ClaudeJsonlEntry {
  return { type: "user", uuid, sessionId: SESSION_ID, cwd, message: { role: "user", content } };
}

function assistantEntry(cwd: string, content: string): ClaudeJsonlEntry {
  return { type: "assistant", sessionId: SESSION_ID, cwd, message: { role: "assistant", content } };
}

function jsonl(entries: ClaudeJsonlEntry[]): string {
  return entries.map((entry) => `${JSON.stringify(entry)}\n`).join("");
}

function timelineText(entries: ReadonlyArray<{ item: { type: string; text?: string } }>): string {
  return entries
    .filter(
      (entry): entry is { item: { type: "user_message" | "assistant_message"; text: string } } =>
        entry.item.type === "user_message" || entry.item.type === "assistant_message",
    )
    .map((entry) => entry.item.text)
    .join("\n");
}

describe("daemon E2E - Reload agent brings in what the on-disk session added", () => {
  let root: string;
  let cwd: string;
  let sessionFile: string;
  let daemon: TestDaemon;
  let client: DaemonClient;

  beforeEach(async () => {
    root = mkdtempSync(path.join(tmpdir(), "claude-refresh-"));
    cwd = path.join(root, "work");
    mkdirSync(cwd);
    const configDir = path.join(root, "claude-config");
    const projectDir = claudeProjectDirSync(cwd, { configDir });
    mkdirSync(projectDir, { recursive: true });
    sessionFile = path.join(projectDir, `${SESSION_ID}.jsonl`);
    writeFileSync(
      sessionFile,
      jsonl([userEntry(cwd, "first hello", "user-uuid-1"), assistantEntry(cwd, "first reply")]),
    );

    daemon = await TestDaemon.start({
      claude: true,
      providerOverrides: {
        [PROVIDER_ID]: {
          extends: "claude",
          label: "Claude",
          env: { CLAUDE_CONFIG_DIR: configDir },
        },
      },
    });
    client = new DaemonClient({ url: daemon.url });
    await client.connect();
    await client.fetchAgents({ subscribe: {} });
  }, 60_000);

  afterEach(async () => {
    await client?.close().catch(() => undefined);
    await daemon?.close().catch(() => undefined);
    rmSync(root, { recursive: true, force: true });
  }, 60_000);

  const fetchAll = (agentId: string) =>
    client.fetchAgentTimeline(agentId, { direction: "tail", limit: 0, projection: "canonical" });

  test("Reload agent appends entries added externally and keeps the history", async () => {
    const imported = await client.importAgent({ provider: PROVIDER_ID, sessionId: SESSION_ID, cwd });
    expect(imported.id).toBeTruthy();

    const before = await fetchAll(imported.id);
    const beforeText = timelineText(before.entries);
    expect(beforeText).toContain("first hello");
    expect(beforeText).toContain("first reply");
    const epochBefore = before.epoch;
    const countBefore = before.entries.length;

    appendFileSync(
      sessionFile,
      jsonl([userEntry(cwd, "second hello", "user-uuid-2"), assistantEntry(cwd, "second reply")]),
    );

    await client.refreshAgent(imported.id);

    const after = await fetchAll(imported.id);
    const afterText = timelineText(after.entries);
    expect(afterText).toContain("second hello");
    expect(afterText).toContain("second reply");
    expect(after.entries.length).toBeGreaterThan(countBefore);
    // The kept rows are the same rows, so cursors clients hold stay valid.
    expect(after.epoch).toBe(epochBefore);
    expect(after.entries.slice(0, countBefore)).toEqual(before.entries);

    // Reloading again finds nothing new.
    await client.refreshAgent(imported.id);
    const again = await fetchAll(imported.id);
    expect(again.epoch).toBe(epochBefore);
    expect(again.entries).toEqual(after.entries);
  }, 60_000);

  test("Reload agent reports an external edit to an earlier prompt and keeps the history", async () => {
    const imported = await client.importAgent({ provider: PROVIDER_ID, sessionId: SESSION_ID, cwd });
    const before = await fetchAll(imported.id);

    // The session file now holds a different first prompt, with only its spacing changed.
    writeFileSync(
      sessionFile,
      jsonl([
        userEntry(cwd, "first  hello", "user-uuid-1"),
        assistantEntry(cwd, "first reply"),
        userEntry(cwd, "second hello", "user-uuid-2"),
        assistantEntry(cwd, "second reply"),
      ]),
    );

    const refreshed = await client.refreshAgent(imported.id);

    expect(refreshed.historyDiverged).toBe(true);
    const after = await fetchAll(imported.id);
    expect(after.epoch).toBe(before.epoch);
    expect(after.entries).toEqual(before.entries);
  }, 60_000);
});
