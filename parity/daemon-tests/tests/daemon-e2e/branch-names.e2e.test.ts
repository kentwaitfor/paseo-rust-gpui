import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

// The provider for tests answers a question for names with the first line of the message.
const MODEL = { provider: "mock", model: "ten-second-stream" };

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "branch-names-")));
  cwd = path.join(root, "repo");
  mkdirSync(cwd);
  git(cwd, "init", "-q", "-b", "main");
  git(cwd, "config", "commit.gpgsign", "false");
  writeFileSync(path.join(cwd, "file.txt"), "one\n");
  git(cwd, "add", ".");
  git(cwd, "commit", "-q", "-m", "one");
  ctx = await createDaemonTestContext();
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

function git(folder: string, ...args: string[]): string {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  return execFileSync("git", [...person, ...args], { cwd: folder, encoding: "utf8", stdio: "pipe" }).trim();
}

const branch = (folder: string) => git(folder, "branch", "--show-current");

function note(folder: string): { firstAgentBranchAutoName?: Record<string, unknown> } {
  const file = git(folder, "rev-parse", "--path-format=absolute", "--git-path", "paseo/worktree.json");
  return JSON.parse(readFileSync(file, "utf8"));
}

async function shown(id: string) {
  const { entries } = await ctx.client.fetchWorkspaces();
  const entry = entries.find((workspace) => workspace.id === id);
  return { title: entry?.title, branch: entry?.gitRuntime?.currentBranch };
}

async function create(prompt: string, more: Record<string, string> = {}, title?: string) {
  const source = { kind: "worktree" as const, cwd, ...more };
  const agent = { ...MODEL, cwd, initialPrompt: prompt };
  const { workspace, error } = await ctx.client.createWorkspace({ source, agent, ...(title ? { title } : {}) });
  expect(error).toBeNull();
  return { id: workspace!.id, folder: workspace!.workspaceDirectory };
}

test("a branch that nobody named gets its name from the first message", async () => {
  const { id, folder } = await create('"Plan a library visit"', { worktreeSlug: "somewhere" });
  await expect.poll(() => shown(id), { timeout: 10_000 }).toEqual({
    title: "Plan a library visit",
    branch: "plan-a-library-visit",
  });
  // The folder stays where it is.
  expect([path.basename(folder), branch(folder)]).toEqual(["somewhere", "plan-a-library-visit"]);
  expect(note(folder)).toMatchObject({
    changeRequestLookupTarget: { headRef: "plan-a-library-visit", localBranchName: "plan-a-library-visit" },
    firstAgentBranchAutoName: { status: "attempted", placeholderBranchName: "somewhere" },
  });

  const second = await create('"Plan a library visit"');
  await expect.poll(() => branch(second.folder), { timeout: 10_000 }).toBe("plan-a-library-visit-2");
}, 60_000);

test("a title that the user chose stays, and the branch still gets a name", async () => {
  const { id, folder } = await create('"Water the plants"', {}, "Mine");
  await expect.poll(() => branch(folder), { timeout: 10_000 }).toBe("water-the-plants");
  await expect.poll(() => shown(id), { timeout: 10_000 }).toEqual({ title: "Mine", branch: "water-the-plants" });
}, 60_000);

test("a branch that the user named keeps its name", async () => {
  const named = await create('"Count the stars"', { branchName: "mine" });
  git(cwd, "branch", "known");
  const known = await create('"Count the clouds"', { action: "checkout", refName: "known" });
  for (const [{ id, folder }, title, name] of [
    [named, "Count the stars", "mine"],
    [known, "Count the clouds", "known"],
  ] as const) {
    await expect.poll(() => shown(id), { timeout: 10_000 }).toEqual({ title, branch: name });
    expect(note(folder).firstAgentBranchAutoName).toBeUndefined();
  }
}, 60_000);

test("the worktree of a new agent and older requests get names too", async () => {
  const worktree = { mode: "branch-off" as const, newBranch: "start" };
  const agent = await ctx.client.createAgent({ ...MODEL, cwd, initialPrompt: '"Sort the books"', worktree });
  await expect.poll(() => branch(agent.cwd), { timeout: 10_000 }).toBe("sort-the-books");
  // Here no agent says which model to ask.
  await ctx.client.patchDaemonConfig({ metadataGeneration: { providers: [MODEL] } });
  const old = await ctx.client.createPaseoWorktree({ cwd, firstAgentContext: { prompt: '"Fold the map"' } });
  await expect.poll(() => shown(old.workspace!.id), { timeout: 10_000 }).toEqual({
    title: "Fold the map",
    branch: "fold-the-map",
  });
  // Without a message there is nothing to name a branch after, and it waits.
  const none = await ctx.client.createPaseoWorktree({ cwd, worktreeSlug: "quiet" });
  const folder = none.workspace!.workspaceDirectory;
  expect(branch(folder)).toBe("quiet");
  expect(note(folder).firstAgentBranchAutoName).toMatchObject({ status: "pending" });
}, 60_000);
