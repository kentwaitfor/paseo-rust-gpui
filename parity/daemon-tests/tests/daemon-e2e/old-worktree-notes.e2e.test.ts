import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let root: string;
let cwd: string;
let home: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "old-notes-")));
  [cwd, home] = [path.join(root, "repo"), path.join(root, "home")];
  mkdirSync(cwd);
  mkdirSync(home);
  git(cwd, "init", "-q", "-b", "main");
  git(cwd, "commit", "-q", "--allow-empty", "-m", "one");
  ctx = await createDaemonTestContext({ paseoHomeRoot: home });
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

function git(folder: string, ...args: string[]): string {
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
  return execFileSync("git", [...person, ...args], { cwd: folder, encoding: "utf8", stdio: "pipe" }).trim();
}

const place = (folder: string) =>
  git(folder, "rev-parse", "--path-format=absolute", "--git-path", "paseo/worktree.json");
const note = (folder: string) => readFileSync(place(folder), "utf8");

async function worktree(name: string): Promise<string> {
  const { workspace, error } = await ctx.client.createPaseoWorktree({ cwd, worktreeSlug: name });
  expect(error).toBeNull();
  return workspace!.workspaceDirectory;
}

test("notes of older versions get the branch when the daemon starts", async () => {
  const [old, moved, damaged, current] = [
    await worktree("old"),
    await worktree("moved"),
    await worktree("damaged"),
    await worktree("current"),
  ];
  await ctx.cleanup();
  const { changeRequestLookupTarget: target, ...rest } = JSON.parse(note(old));
  expect(target).toEqual({ headRef: "old", localBranchName: "old" });
  for (const folder of [old, moved]) writeFileSync(place(folder), JSON.stringify(rest));
  // This happened while no daemon looked, so clients still know the old name.
  git(moved, "switch", "-q", "-c", "elsewhere");
  writeFileSync(place(damaged), "{");
  const other = { ...rest, changeRequestLookupTarget: { headRef: "theirs", headRepositoryOwner: "team" } };
  writeFileSync(place(current), JSON.stringify(other));

  ctx = await createDaemonTestContext({ paseoHomeRoot: home });
  expect(JSON.parse(note(old))).toEqual({ ...rest, changeRequestLookupTarget: target });
  expect(JSON.parse(note(moved)).changeRequestLookupTarget).toEqual({ headRef: "moved", localBranchName: "moved" });
  expect(note(damaged)).toBe("{");
  expect(JSON.parse(note(current))).toEqual(other);
}, 60_000);
