// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/concurrent-agent-refresh.e2e.test.ts. The setup was changed:
// - Paseo holds the history of its fake provider. Here the stand-in for Codex holds the resume, or lets it fail.
// - Agents get a turn first, because Codex saves nothing before that.
// - For the same id in two daemons, the second one starts with a copy of the first one's home folder.
import { execFileSync } from "node:child_process";
import { cpSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { afterEach, expect, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

const RESUME = "thread/resume";
const cleanups: (() => Promise<void>)[] = [];
afterEach(async () => {
  for (const cleanup of cleanups.splice(0).reverse()) await cleanup();
});

async function open(folders?: { paseoHomeRoot: string; workDir: string }, appVersions = ["0.14.0", "0.14.0"]) {
  const daemon = await TestDaemon.start(folders);
  const clients = appVersions.map((appVersion) => new DaemonClient({ url: daemon.url, appVersion }));
  cleanups.push(async () => {
    daemon.codex.release(RESUME);
    await Promise.all(clients.map((client) => client.close()));
    await daemon.close();
  });
  await Promise.all(clients.map((client) => client.connect()));
  await Promise.all(clients.map((client) => client.fetchAgents({ subscribe: {} })));
  return { daemon, clients, codex: daemon.codex };
}

async function createAgent({ daemon, clients }: Awaited<ReturnType<typeof open>>, workspaceId?: string) {
  const agent = await clients[0].createAgent({ provider: "codex", cwd: daemon.workDir, workspaceId });
  await clients[0].sendMessage(agent.id, "Say hello");
  expect((await clients[0].waitForFinish(agent.id, 10_000)).status).toBe("idle");
  return agent;
}

test("refreshes from separate connections share the reload until history is ready", async () => {
  const setup = await open();
  const { clients, codex } = setup;
  const agent = await createAgent(setup);
  codex.hold(RESUME);
  const first = clients[0].refreshAgent(agent.id);
  await codex.arrived(RESUME);
  const second = clients[1].refreshAgent(agent.id);
  // The following RPC traverses the same connection after the second refresh request.
  await clients[1].fetchAgents();
  codex.release(RESUME);
  const results = await Promise.all([first, second]);
  expect(results.map((result) => result.agentId)).toEqual([agent.id, agent.id]);
  expect(codex.requests(RESUME)).toHaveLength(1);
  await clients[0].refreshAgent(agent.id);
  expect(codex.requests(RESUME)).toHaveLength(2);
});

test("refreshing the same id in separate daemons does not share a provider reload", async () => {
  const homes = mkdtempSync(path.join(tmpdir(), "concurrent-refresh-"));
  cleanups.push(async () => rmSync(homes, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }));
  const workDir = path.join(homes, "work");
  const [firstHome, secondHome] = [path.join(homes, "first"), path.join(homes, "second")];
  const before = await open({ paseoHomeRoot: firstHome, workDir });
  const agent = await createAgent(before);
  await cleanups.pop()?.();
  cpSync(firstHome, secondHome, { recursive: true });

  const firstDaemon = await open({ paseoHomeRoot: firstHome, workDir });
  const secondDaemon = await open({ paseoHomeRoot: secondHome, workDir });
  firstDaemon.codex.hold(RESUME);
  const first = firstDaemon.clients[0].refreshAgent(agent.id);
  await firstDaemon.codex.arrived(RESUME);
  const second = secondDaemon.clients[0].refreshAgent(agent.id);
  await secondDaemon.clients[0].fetchAgents();
  // The other daemon must finish without releasing the first one's provider history.
  const independent = await Promise.race([second.then(() => true), delay(5000, false)]);
  firstDaemon.codex.release(RESUME);
  await Promise.all([first, second]);
  expect(independent).toBe(true);
});

test("concurrent refreshes share a failure and a later retry starts a new reload", async () => {
  const setup = await open();
  const { clients, codex } = setup;
  const agent = await createAgent(setup);
  codex.hold(RESUME);
  codex.failOnce(RESUME, "provider resume failed");
  const first = clients[0].refreshAgent(agent.id);
  // Attach handlers before releasing the rejected provider operation.
  const outcome = Promise.allSettled([first]);
  await codex.arrived(RESUME);
  const second = clients[1].refreshAgent(agent.id);
  const retryOutcome = Promise.allSettled([second]);
  await clients[1].fetchAgents();
  codex.release(RESUME);
  const results = [...(await outcome), ...(await retryOutcome)];
  expect(results.map((result) => result.status)).toEqual(["rejected", "rejected"]);
  for (const result of results) {
    if (result.status === "rejected")
      expect(String(result.reason)).toContain("provider resume failed");
  }
  expect(codex.requests(RESUME)).toHaveLength(1);
  await expect(clients[0].refreshAgent(agent.id)).resolves.toMatchObject({ agentId: agent.id });
  expect(codex.requests(RESUME)).toHaveLength(2);
});

test("a legacy caller restores its workspace when joining a modern refresh", async () => {
  const setup = await open(undefined, ["0.1.105", "0.1.104"]);
  const {
    daemon: { workDir: cwd },
    clients: [modern, legacy],
    codex,
  } = setup;
  execFileSync("git", ["init", "-b", "main", cwd], { stdio: "pipe" });
  const identity = ["-c", "user.name=Paseo Test", "-c", "user.email=test@example.com"];
  execFileSync(
    "git",
    [...identity, "-c", "commit.gpgsign=false", "commit", "--allow-empty", "-m", "fixture"],
    { cwd, stdio: "pipe" },
  );
  const created = await modern.createWorkspace({ source: { kind: "directory", path: cwd } });
  expect(created.error).toBeNull();
  const workspace = created.workspace!;
  const agent = await createAgent(setup, workspace.id);
  const isListed = async (client: DaemonClient) =>
    (await client.fetchWorkspaces()).entries.some((entry) => entry.id === workspace.id);
  await modern.archiveWorkspace(workspace.id);
  expect(await isListed(modern)).toBe(false);
  codex.hold(RESUME);
  const first = modern.refreshAgent(agent.id);
  await codex.arrived(RESUME);
  expect(await isListed(modern)).toBe(false);
  const joining = legacy.refreshAgent(agent.id);
  const outcomes = Promise.allSettled([first, joining]);
  try {
    await expect.poll(() => isListed(legacy), { timeout: 5000 }).toBe(true);
  } finally {
    codex.release(RESUME);
  }
  expect((await outcomes).map((result) => result.status)).toEqual(["fulfilled", "fulfilled"]);
});
