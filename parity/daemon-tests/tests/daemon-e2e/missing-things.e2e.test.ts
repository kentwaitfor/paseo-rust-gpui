// What a client gets that asks for an agent, a question or a workspace which is gone, and an older client that removes a
// project. This is our own test. It compares the port with Paseo 0.22.4.
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let context: DaemonTestContext;

beforeEach(async () => {
  context = await createDaemonTestContext();
});

afterEach(() => context.cleanup());

test("an agent that is gone cannot be stopped", async () => {
  const agent = randomUUID();
  await expect(context.client.cancelAgent(agent)).rejects.toThrow(`Agent ${agent} not found`);
}, 30_000);

test("an answer to a question that is not there changes nothing", async () => {
  const { client, daemon } = context;
  const agents = [];
  for (const prompt of ["Say one", "Say two"]) {
    const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir, initialPrompt: prompt });
    await client.waitForFinish(id, 10_000);
    agents.unshift(id);
  }
  const history = async () => (await client.fetchAgentHistory()).entries.map(({ agent }) => agent.id);
  expect(await history()).toEqual(agents);
  await client.respondToPermission(agents[1]!, "missing", { behavior: "allow" });
  // Nobody says when it is over.
  await delay(500);
  expect(await history()).toEqual(agents);
}, 30_000);

test("a client without archive warnings gets the removed workspaces in their usual order", async () => {
  const { client, daemon } = context;
  const git = (...args: string[]) => execFileSync("git", ["-C", daemon.workDir, ...args]);
  git("init", "-q", "-b", "main");
  git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "one");
  const main = (await client.openProject(daemon.workDir)).workspace;
  const source = { kind: "worktree", cwd: daemon.workDir, action: "branch-off", branchName: "feature/one" } as const;
  const worktree = (await client.createWorkspace({ source })).workspace;
  const removed = await client.removeProject(main?.projectId as string);
  // The worktree is in a deeper folder.
  expect(removed.removedWorkspaceIds).toEqual([main?.id, worktree?.id]);
}, 30_000);

test("the base branch of an archived workspace stays", async () => {
  const { client, daemon } = context;
  const git = (...args: string[]) => execFileSync("git", ["-C", daemon.workDir, ...args]);
  git("init", "-q", "-b", "main");
  git("-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "one");
  const id = (await client.openProject(daemon.workDir)).workspace!.id;
  await client.archiveWorkspace(id);
  const change = client.setWorkspaceBaseBranch({ workspaceId: id, baseRef: "main" });
  await expect(change).rejects.toThrow("Workspace is unavailable");
}, 30_000);
