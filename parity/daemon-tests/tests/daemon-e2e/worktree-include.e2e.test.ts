// The first test follows "worktree includes reach the first agent without copying tracked or unignored files" in Paseo
// 0.22.4, packages/server/src/server/plugins/lifecycle.e2e.test.ts. That one needs a plugin to look into the folders.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "worktree-include-")));
  cwd = path.join(root, "repo");
  mkdirSync(path.join(cwd, "config"), { recursive: true });
  git(cwd, "init", "-q", "-b", "main");
  git(cwd, "config", "commit.gpgsign", "false");
  write(cwd, ".gitignore", ".env\nconfig/*.local.json\nnode_modules/\n");
  write(cwd, ".worktreeinclude", ".env\nconfig/*.local.json\nunignored.txt\n");
  write(cwd, "config/tracked.local.json", "git version");
  git(cwd, "add", ".gitignore", ".worktreeinclude");
  git(cwd, "add", "-f", "config/tracked.local.json");
  git(cwd, "commit", "-q", "-m", "one");
  write(cwd, ".env", "from the source");
  write(cwd, "config/app.local.json", "local");
  write(cwd, "config/tracked.local.json", "not committed");
  write(cwd, "unignored.txt", "not ignored");
  mkdirSync(path.join(cwd, "node_modules"));
  write(cwd, "node_modules/.env", "of a package");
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

const write = (folder: string, file: string, text: string) => writeFileSync(path.join(folder, file), text);

function read(folder: string, file: string): string | null {
  const place = path.join(folder, file);
  return existsSync(place) ? readFileSync(place, "utf8") : null;
}

const create = (name: string, more: { cwd?: string; baseBranch?: string } = {}) =>
  ctx.client.createWorkspace({
    source: { kind: "worktree", cwd, branchName: name, worktreeSlug: name, ...more },
  });

async function made(name: string, more: { cwd?: string; baseBranch?: string } = {}): Promise<string> {
  const { workspace, error } = await create(name, more);
  expect(error).toBeNull();
  return workspace!.workspaceDirectory;
}

const FILES = [".env", "config/app.local.json", "config/tracked.local.json", "unignored.txt", "node_modules/.env"];
const all = (folder: string) => FILES.map((file) => read(folder, file));

test("a new worktree gets the ignored files that the project names", async () => {
  const first = await made("first");
  expect(all(first)).toEqual(["from the source", "local", "git version", null, null]);
  expect(git(first, "status", "--porcelain")).toBe("");

  // They come from the checkout that the user is in, and that can be a worktree. A folder in it is enough.
  write(first, ".env", "from the worktree");
  const nested = await made("nested", { cwd: path.join(first, "config") });
  expect(all(path.dirname(nested)).slice(0, 3)).toEqual(["from the worktree", "local", "git version"]);

  // A file of the branch counts more.
  git(first, "add", "-f", ".env");
  git(first, "commit", "-q", "-m", "two");
  const known = await made("known", { baseBranch: "first" });
  expect(all(known).slice(0, 2)).toEqual(["from the worktree", "local"]);

  rmSync(path.join(cwd, ".worktreeinclude"));
  const none = await made("none");
  expect(all(none)).toEqual([null, null, "git version", null, null]);
}, 60_000);

test("the setup commands find the files", async () => {
  write(cwd, "paseo.json", JSON.stringify({ worktree: { setup: "cat .env > seen" } }));
  const folder = await made("prepared");
  await expect.poll(() => read(folder, "seen"), { timeout: 15_000 }).toBe("from the source");
}, 60_000);

test("a worktree with code that the user does not trust gets nothing", async () => {
  const source = { kind: "change_request", forge: "github", number: 7, headRepository: "ann/app" };
  git(cwd, "branch", "foreign");
  git(cwd, "config", "branch.foreign.paseoUntrustedSource", JSON.stringify(source));
  const folder = await made("careful", { baseBranch: "foreign" });
  expect(all(folder)).toEqual([null, null, "git version", null, null]);
}, 60_000);

test("without all of the files there is no worktree", async () => {
  git(cwd, "switch", "-q", "-c", "blocked");
  git(cwd, "rm", "-q", "-r", "--cached", "config");
  git(cwd, "commit", "-q", "-m", "two");
  const blob = execFileSync("git", ["hash-object", "-w", "--stdin"], { cwd, input: "a file" }).toString().trim();
  git(cwd, "update-index", "--add", "--cacheinfo", `100644,${blob},config`);
  git(cwd, "commit", "-q", "-m", "three");
  git(cwd, "symbolic-ref", "HEAD", "refs/heads/main");
  git(cwd, "reset", "-q");
  const before = git(cwd, "worktree", "list", "--porcelain");
  const { workspace, error } = await create("fails", { baseBranch: "blocked" });
  expect(workspace).toBeNull();
  expect(error).toBe(
    "Plugin worktree-include worktree.create.after failed: " +
      'Cannot copy "config/app.local.json": destination path component "config" is not a directory',
  );
  expect(git(cwd, "worktree", "list", "--porcelain")).toBe(before);
  expect((await ctx.client.fetchWorkspaces()).entries).toEqual([]);
}, 60_000);
