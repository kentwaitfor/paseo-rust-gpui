// This is our own test. It compares the port with Paseo 0.22.4.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { DaemonClient } from "../../support/daemon-client.ts";

const MODEL = { provider: "mock", model: "ten-second-stream" };
const capabilities = { [CLIENT_CAPS.projectlessWorkspaces]: true };
const firstAgentContext = { prompt: "Water the plants" };

let ctx: DaemonTestContext;
let root: string;
let cwd: string;
let clients: DaemonClient[];
/** What each client was told of each workspace, in this order. */
let told: Map<string, string[]>[];

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "first-agent-")));
  cwd = path.join(root, "repo");
  mkdirSync(cwd);
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd });
  execFileSync("git", [...person, "commit", "-q", "--allow-empty", "-m", "one"], { cwd });
  ctx = await createDaemonTestContext();
  clients = [];
  told = [];
  for (const _ of ["asks", "watches"]) {
    const client = new DaemonClient({ url: ctx.daemon.url, capabilities });
    clients.push(client);
    await client.connect();
    const seen = new Map<string, string[]>();
    told.push(seen);
    client.on("workspace_update", ({ payload }) => {
      if (payload.kind !== "upsert") return;
      const { id, status } = payload.workspace;
      seen.set(id, [...(seen.get(id) ?? []), status]);
    });
    await client.fetchWorkspaces({ subscribe: {} });
  }
}, 60_000);

afterEach(async () => {
  for (const client of clients) await client.close();
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

/** The status that each client heard first. */
async function first(id: string | undefined) {
  expect(id).toBeTruthy();
  await expect.poll(() => told.every((seen) => seen.has(id!)), { timeout: 10_000 }).toBe(true);
  return told.map((seen) => seen.get(id!)![0]);
}

const RUNNING = ["running", "running"];
const DONE = ["done", "done"];

test("every client sees a new workspace as running if its first message is known", async () => {
  const sources = [
    { kind: "directory", path: cwd },
    { kind: "managed_directory" },
    { kind: "worktree", cwd, worktreeSlug: "one" },
  ] as const;
  for (const source of sources) {
    const made = await clients[0]!.createWorkspace({ source, firstAgentContext });
    expect(made.error).toBeNull();
    expect(await first(made.workspace?.id), source.kind).toEqual(RUNNING);
    // The answer has the true status.
    expect(made.workspace?.status, source.kind).toBe("done");
  }
  const old = await clients[0]!.createPaseoWorktree({ cwd, worktreeSlug: "two", firstAgentContext });
  expect(await first(old.workspace?.id)).toEqual(RUNNING);
}, 60_000);

test("without a first message it is done", async () => {
  const made = await clients[0]!.createWorkspace({ source: { kind: "directory", path: cwd } });
  expect(await first(made.workspace?.id)).toEqual(DONE);
  const tree = await clients[0]!.createPaseoWorktree({ cwd, worktreeSlug: "one" });
  expect(await first(tree.workspace?.id)).toEqual(DONE);
}, 60_000);

test("a workspace that is made with its agent is running", async () => {
  const agent = { ...MODEL, cwd, initialPrompt: firstAgentContext.prompt };
  const source = { kind: "directory", path: cwd } as const;
  const both = await clients[0]!.createWorkspace({ source, agent, firstAgentContext });
  expect(await first(both.workspace?.id)).toEqual(RUNNING);
  const only = await clients[0]!.createWorkspace({ source, agent });
  expect(await first(only.workspace?.id)).toEqual(RUNNING);
  const alone = await clients[0]!.createAgent({ ...MODEL, cwd, initialPrompt: "Hello" });
  expect(await first(alone.workspaceId)).toEqual(RUNNING);
  const worktree = { mode: "branch-off", newBranch: "three" } as const;
  const tree = await clients[0]!.createAgent({ ...MODEL, cwd, initialPrompt: "Hello", worktree });
  expect(await first(tree.workspaceId)).toEqual(RUNNING);
}, 60_000);

test("for a schedule only a worktree is running before its agent starts", async () => {
  for (const [isolation, status] of [
    ["local", DONE],
    ["worktree", RUNNING],
  ] as const) {
    const config = { provider: "codex", cwd, isolation, archiveOnFinish: false };
    const { schedule } = await clients[0]!.scheduleCreate({
      prompt: firstAgentContext.prompt,
      cadence: { type: "cron", expression: "0 0 1 1 *" },
      target: { type: "new-agent", config },
    });
    const ran = await clients[0]!.scheduleRunOnce({ id: schedule!.id });
    expect(ran.error).toBeNull();
    const { schedule: after } = await clients[0]!.scheduleInspect({ id: schedule!.id });
    expect(await first(after!.runs[0]!.workspaceId ?? undefined), isolation).toEqual(status);
  }
}, 60_000);
