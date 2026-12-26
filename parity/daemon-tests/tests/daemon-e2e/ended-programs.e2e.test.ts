// This is our own test. It compares the port with Paseo 0.22.4: what clients hear when a provider's program ends while the
// daemon waits for it. The programs are stand-ins.
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, onTestFinished, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";
import type { TestDaemonOptions } from "../../support/daemon-program.ts";

async function start(options: TestDaemonOptions) {
  const ctx = await createDaemonTestContext({ mcpEnabled: false, ...options });
  onTestFinished(() => ctx.cleanup(), 30_000);
  return ctx;
}

test.each([
  { endsWith: "SIGKILL", hears: "Background work stop: connection lost" },
  { endsWith: "1", hears: "Background work stop: connection lost" },
  { endsWith: "0", hears: "Background work stop: connection lost" },
  { endsWith: "", hears: "No such task" },
])("stopping a command of Claude that answers with '$endsWith'", { timeout: 60_000 }, async ({ endsWith, hears }) => {
  const program = path.join(import.meta.dirname, "../../stand-ins/claude-with-helpers.cjs");
  const claude = { command: [process.execPath, program], env: { ENDS_WITH: endsWith } };
  const { client, daemon } = await start({ providerOverrides: { claude } });
  const agent = await client.createAgent({ provider: "claude", cwd: daemon.workDir });
  await client.sendMessage(agent.id, "wait in the background");
  await expect.poll(() => client.listAgentBackgroundWork(agent.id), { timeout: 10_000 }).toHaveLength(1);
  const [work] = await client.listAgentBackgroundWork(agent.id);
  await expect(client.stopAgentBackgroundWork(agent.id, work)).rejects.toThrow(new Error(hears));
});

test.each([
  { ends: "echo 'wrong setting' >&2; echo 'line 2' >&2; exit 3", how: " with code 3 and signal null\nwrong setting\nline 2" },
  { ends: "exit 0", how: "" },
  { ends: "kill -9 $$", how: " with code null and signal SIGKILL" },
])("Codex cannot start: $ends", { timeout: 60_000 }, async ({ ends, how }) => {
  const folder = await mkdtemp(path.join(tmpdir(), "ended-codex-"));
  onTestFinished(() => rm(folder, { recursive: true, force: true }));
  const version = "[ \"$1\" = --version ] && echo 'codex-cli 0.180.0' && exit 0";
  await writeFile(path.join(folder, "codex"), `#!/bin/sh\n${version}\n${ends}\n`, { mode: 0o755 });
  const { client, daemon } = await start({ env: { PATH: `${folder}:/usr/bin:/bin` } });
  const hears = `Codex app-server exited${how}`;

  const { diagnostic } = await client.getProviderDiagnostic("codex");
  expect(diagnostic).toContain(`\n  Status: Error: ${hears}`);
  const config = { provider: "codex", cwd: daemon.workDir, modeId: "full-access" };
  await expect(client.createAgent({ config })).rejects.toThrow(new Error(hears));
});
