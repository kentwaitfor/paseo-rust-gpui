// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/claude-provider-config-dir-history.e2e.test.ts.
// Only the setup was changed.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import { claudeProjectDirSync } from "../../support/claude-project-dir.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

const PROVIDER_ID = "claude-secondary";
const SESSION_ID = "provider-config-dir-session";

function timelineText(entries: ReadonlyArray<{ item: { type: string; text?: string } }>): string {
  return entries
    .filter(
      (entry): entry is { item: { type: "user_message" | "assistant_message"; text: string } } =>
        entry.item.type === "user_message" || entry.item.type === "assistant_message",
    )
    .map((entry) => entry.item.text)
    .join("\n");
}

describe("daemon E2E - Claude history lives in the provider's CLAUDE_CONFIG_DIR", () => {
  let tempRoot: string;
  let paseoHomeRoot: string;
  let providerConfigDir: string;
  let cwd: string;
  let daemon: TestDaemon | undefined;
  let client: DaemonClient | undefined;

  beforeEach(() => {
    tempRoot = mkdtempSync(path.join(tmpdir(), "claude-provider-config-dir-"));
    paseoHomeRoot = path.join(tempRoot, "paseo-home");
    providerConfigDir = path.join(tempRoot, "custom-claude-dir");
    cwd = path.join(tempRoot, "repo");
    mkdirSync(paseoHomeRoot, { recursive: true });
    mkdirSync(cwd, { recursive: true });

    const projectDir = claudeProjectDirSync(cwd, { configDir: providerConfigDir });
    mkdirSync(projectDir, { recursive: true });
    writeFileSync(
      path.join(projectDir, `${SESSION_ID}.jsonl`),
      [
        {
          type: "user",
          uuid: "user-uuid-1",
          sessionId: SESSION_ID,
          cwd,
          message: { role: "user", content: "hello from the custom config dir" },
        },
        {
          type: "assistant",
          sessionId: SESSION_ID,
          cwd,
          message: { role: "assistant", content: "reply from the custom config dir" },
        },
        { type: "custom-title", customTitle: "Renamed provider session", sessionId: SESSION_ID },
      ]
        .map((entry) => `${JSON.stringify(entry)}\n`)
        .join(""),
      "utf8",
    );
  });

  afterEach(async () => {
    await client?.close().catch(() => undefined);
    await daemon?.close().catch(() => undefined);
    client = undefined;
    daemon = undefined;
    rmSync(tempRoot, { recursive: true, force: true });
  }, 60_000);

  async function startDaemon(): Promise<DaemonClient> {
    daemon = await TestDaemon.start({
      paseoHomeRoot,
      claude: true,
      // The daemon's own environment does not name the directory; only the provider's env does.
      env: { CLAUDE_CONFIG_DIR: undefined },
      providerOverrides: {
        [PROVIDER_ID]: {
          extends: "claude",
          label: "Claude (secondary)",
          env: { CLAUDE_CONFIG_DIR: providerConfigDir },
        },
      },
    });
    client = new DaemonClient({ url: daemon.url });
    await client.connect();
    await client.fetchAgents({ subscribe: {} });
    return client;
  }

  async function stopDaemon(): Promise<void> {
    await client?.close();
    await daemon?.close();
    client = undefined;
    daemon = undefined;
  }

  test("an agent's timeline survives a daemon restart", async () => {
    const firstClient = await startDaemon();
    const agent = await firstClient.importAgent({
      provider: PROVIDER_ID,
      sessionId: SESSION_ID,
      cwd,
    });
    expect(agent.title).toBe("Renamed provider session");
    await stopDaemon();

    const restartedClient = await startDaemon();
    const timeline = await restartedClient.fetchAgentTimeline(agent.id, {
      direction: "tail",
      limit: 0,
      projection: "canonical",
    });

    const text = timelineText(timeline.entries);
    expect(text).toContain("hello from the custom config dir");
    expect(text).toContain("reply from the custom config dir");
  }, 60_000);

  test("the import list finds the provider's sessions", async () => {
    const daemonClient = await startDaemon();
    const recent = await daemonClient.fetchRecentProviderSessions({
      cwd,
      providers: [PROVIDER_ID],
    });

    expect(recent.entries.map((entry) => entry.providerHandleId)).toContain(SESSION_ID);
  }, 60_000);
});
