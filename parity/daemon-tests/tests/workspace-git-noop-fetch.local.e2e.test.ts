// In place of Paseo 0.22.4, packages/server/src/server/workspace-git-noop-fetch.local.e2e.test.ts, written anew.
// That one makes the part of the daemon that follows repositories in its own process, holds its fetch and asks it what it
// did. Here a whole daemon runs, and a stand-in for `git` holds the fetch and writes down each command. So these things
// differ:
// - What counts is what a client is told about each worktree, and not how often the daemon looked inside.
// - The exact number and kind of commands is a matter of the program. What is kept is that a fetch without news about a
//   worktree makes the daemon read none, and that a new commit on `origin/main` reaches every worktree.
import { execFile } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";
import type { GitCall } from "../support/daemon-program.ts";
import { git, gitCallsDuring, gitIsQuiet, gitOperation } from "../support/git-work.ts";
import { saveSiblingWorktrees } from "../support/sibling-worktrees.ts";

const SIBLING_COUNT = 59;
const REMOTE_REF_COUNT = 19_500;
const LONG_MS = 120_000;
/** What the daemon asks about each worktree when it reads it. */
const READING = ["status", "rev-list", "diff", "merge-base", "ls-files"];

let root: string;
let repoRoot: string;
let originRoot: string;
let paseoHomeRoot: string;
let siblings: string[];

beforeAll(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "paseo-noop-fetch-")));
  repoRoot = join(root, "repo");
  originRoot = join(root, "origin.git");
  paseoHomeRoot = join(root, "home");
  mkdirSync(repoRoot);
  git(repoRoot, ["init", "-b", "main"]);
  git(repoRoot, ["config", "user.email", "repro@example.com"]);
  git(repoRoot, ["config", "user.name", "Repro"]);
  writeFileSync(join(repoRoot, "README.md"), "no-op fetch repro\n");
  git(repoRoot, ["add", "README.md"]);
  git(repoRoot, ["commit", "-m", "initial"]);

  git(root, ["init", "--bare", originRoot]);
  git(originRoot, ["config", "user.email", "repro@example.com"]);
  git(originRoot, ["config", "user.name", "Repro"]);
  git(repoRoot, ["remote", "add", "origin", originRoot]);
  git(repoRoot, ["push", "--quiet", "-u", "origin", "main"]);
  const head = git(repoRoot, ["rev-parse", "HEAD"]);
  const updates = Array.from(
    { length: REMOTE_REF_COUNT },
    (_, index) => `update refs/heads/load/${index.toString().padStart(5, "0")} ${head}`,
  );
  git(originRoot, ["update-ref", "--stdin"], `${updates.join("\n")}\n`);
  git(originRoot, ["pack-refs", "--all", "--prune"]);
  git(repoRoot, ["fetch", "--quiet", "origin", "--prune"]);
  git(repoRoot, ["pack-refs", "--all", "--prune"]);
  ({ siblings } = saveSiblingWorktrees(repoRoot, join(root, "worktrees"), paseoHomeRoot, SIBLING_COUNT));
}, 120_000);

afterAll(() => rmSync(root, { recursive: true, force: true }), 120_000);

/** One more commit on a branch of `origin`. */
function advanceOrigin(branch: string): void {
  const ref = `refs/heads/${branch}`;
  const previous = git(originRoot, ["rev-parse", ref]);
  const tree = git(originRoot, ["show", "-s", "--format=%T", previous]);
  const next = git(originRoot, ["commit-tree", tree, "-p", previous], `advance ${ref}\n`);
  git(originRoot, ["update-ref", ref, next, previous]);
}

/** A fetch by somebody else. It takes a while, so the daemon goes on in the meantime. */
async function fetchOutside(): Promise<void> {
  await promisify(execFile)("git", ["fetch", "origin", "--prune"], { cwd: repoRoot });
}

/** How far each worktree is behind `origin/main` once everything has arrived. */
function expectedBehind(): number {
  return Number(git(originRoot, ["rev-list", "--count", "refs/heads/load/09999..refs/heads/main"]));
}

interface Watched {
  ctx: DaemonTestContext;
  /** What the client knows about each worktree. */
  behind: Map<string, number | undefined>;
  /** How often it was told of any since the last reset. */
  updates: number;
}

/** Runs a daemon whose client looks at each worktree, until all of them were read. */
async function withWarmWorktrees(hold: boolean, work: (watched: Watched, mayFetch: () => void) => Promise<void>) {
  const ctx = await createDaemonTestContext({
    paseoHomeRoot,
    mcpEnabled: false,
    logsGit: true,
    env: { PASEO_GIT_MAX_PROCESSES_PER_SECOND: "64" },
  });
  const mayFetch = hold ? ctx.daemon.holdGitFetch() : () => {};
  try {
    const watched: Watched = { ctx, behind: new Map(), updates: 0 };
    ctx.client.subscribe((event) => {
      if (event.type !== "workspace_update" || event.payload.kind !== "upsert") return;
      const { id, gitRuntime } = event.payload.workspace;
      watched.behind.set(id, gitRuntime?.aheadBehind?.behind);
      watched.updates += 1;
    });
    await ctx.client.fetchWorkspaces({ page: { limit: 200 }, subscribe: {} });
    for (const cwd of siblings) await ctx.client.getCheckoutStatus(cwd);
    const isWarm = () =>
      watched.behind.size === SIBLING_COUNT && ctx.daemon.gitCalls().some((call) => gitOperation(call) === "fetch");
    await expect.poll(isWarm, { timeout: LONG_MS }).toBe(true);
    await gitIsQuiet(ctx.daemon, 6_000, LONG_MS);
    watched.updates = 0;
    await work(watched, mayFetch);
  } finally {
    mayFetch();
    await ctx.cleanup();
  }
}

/** What happens once the daemon's own fetch goes on. */
async function duringOwnFetch(
  beforeFetch: () => void,
  duringFetch: (watched: Watched) => unknown = () => {},
): Promise<Watched & { calls: GitCall[] }> {
  let result: (Watched & { calls: GitCall[] }) | undefined;
  await withWarmWorktrees(true, async (watched, mayFetch) => {
    beforeFetch();
    const goOn = async () => {
      mayFetch();
      await duringFetch(watched);
    };
    const calls = await gitCallsDuring(watched.ctx.daemon, goOn, 6_000, LONG_MS);
    result = { ...watched, calls };
  });
  if (!result) throw new Error("The daemon did not get that far");
  return result;
}

function expectIdle({ calls, updates }: { calls: GitCall[]; updates: number }): void {
  expect(calls.filter((call) => READING.includes(gitOperation(call)))).toEqual([]);
  expect(calls.length).toBeLessThan(SIBLING_COUNT);
  expect(updates).toBe(0);
}

function expectEachToBeBehind({ behind }: Watched, count: number): void {
  expect([...behind.values()]).toEqual(Array.from({ length: SIBLING_COUNT }, () => count));
}

test("a no-op fetch does not refresh sibling worktrees", async () => {
  expectIdle(await duringOwnFetch(() => {}));
}, 240_000);

test("an origin/main update reaches 59 sibling worktrees once", async () => {
  const result = await duringOwnFetch(() => advanceOrigin("main"));
  expectEachToBeBehind(result, expectedBehind());
  expect(result.updates).toBe(SIBLING_COUNT);
}, 240_000);

test("an overlapping external no-op fetch stays idle", async () => {
  expectIdle(await duringOwnFetch(() => {}, fetchOutside));
}, 240_000);

test("an overlapping external fetch of one main update reaches each worktree once", async () => {
  const result = await duringOwnFetch(() => advanceOrigin("main"), fetchOutside);
  expectEachToBeBehind(result, expectedBehind());
  expect(result.updates).toBe(SIBLING_COUNT);
}, 240_000);

test("an overlapping external fetch of an unrelated branch stays idle", async () => {
  expectIdle(await duringOwnFetch(() => advanceOrigin("load/00000"), fetchOutside));
}, 240_000);

test("a second same-ref fetch during calculation ends with the last commit", async () => {
  const result = await duringOwnFetch(
    () => advanceOrigin("main"),
    async ({ ctx }) => {
      const before = ctx.daemon.gitCalls().length;
      const isCalculating = () =>
        ctx.daemon.gitCalls().slice(before).some((call) => gitOperation(call) === "rev-list");
      await expect.poll(isCalculating, { timeout: LONG_MS, interval: 25 }).toBe(true);
      advanceOrigin("main");
      await fetchOutside();
    },
  );
  expectEachToBeBehind(result, expectedBehind());
  expect(result.updates).toBeLessThanOrEqual(2 * SIBLING_COUNT);
}, 240_000);

test("a standalone external fetch of an unrelated packed branch stays idle", async () => {
  await withWarmWorktrees(false, async (watched) => {
    await delay(6_000);
    advanceOrigin("load/00001");
    const calls = await gitCallsDuring(watched.ctx.daemon, fetchOutside, 6_000, LONG_MS);
    expect(calls).toEqual([]);
    expect(watched.updates).toBe(0);
  });
}, 240_000);
