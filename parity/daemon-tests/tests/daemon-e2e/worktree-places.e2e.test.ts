// What archiving deletes if something else stands where Paseo keeps a worktree. The port copies Paseo 0.22.4 here on
// purpose, although it can delete what Paseo did not make: see issues 312, 313 and 316. Everything is in a temporary
// folder.
import { execFileSync } from "node:child_process";
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  realpathSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";

import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";

import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const UNREADABLE = "Git could not check the worktree for uncommitted changes.";

let ctx: DaemonTestContext;
/** One that shows warnings, as Paseo's own apps do. */
let client: DaemonClient;
let root: string;
let repository: string;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
  client = new DaemonClient({
    url: `ws://127.0.0.1:${ctx.daemon.port}/ws`,
    capabilities: { [CLIENT_CAPS.workspaceArchiveWarnings]: true },
    reconnect: { enabled: false },
  });
  await client.connect();
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "worktree-places-")));
  repository = path.join(root, "projects", "repository");
  mkdirSync(repository, { recursive: true });
  git(repository, "init", "-q", "-b", "main");
  writeFileSync(path.join(repository, ".gitignore"), ".env\n");
  git(repository, "add", ".");
  commit("first");
});

afterEach(async () => {
  await client.close();
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
});

function git(folder: string, ...args: string[]) {
  execFileSync("git", args, { cwd: folder, stdio: "pipe" });
}

function commit(message: string) {
  const author = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"];
  git(repository, ...author, "commit", "-q", "-m", message);
}

async function worktree() {
  const source = { kind: "worktree" as const, cwd: repository, worktreeSlug: "made", baseBranch: "main" };
  const { workspace, error } = await client.createWorkspace({ source });
  if (!workspace) throw new Error(error ?? "no workspace");
  return { id: workspace.id, folder: workspace.workspaceDirectory };
}

function folderWithFile(folder: string) {
  mkdirSync(folder);
  writeFileSync(path.join(folder, "file"), "text");
  return folder;
}

const archive = (id: string, force = false) => client.archiveWorkspace(id, undefined, { force });
const archiveAt = (worktreePath: string, force = false) =>
  client.archivePaseoWorktree({ worktreePath, scope: "worktree", force });
const isLink = (file: string) => lstatSync(file, { throwIfNoEntry: false })?.isSymbolicLink();

test("a worktree that was moved behind a link is deleted there, and the link stays", async () => {
  const { id, folder } = await worktree();
  const moved = path.join(root, "moved");
  renameSync(folder, moved);
  symlinkSync(moved, folder);
  expect(await archive(id)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(moved)).toBe(false);
  expect(isLink(folder)).toBe(true);
});

test("an ordinary folder behind a link is deleted only by force", async () => {
  const { id, folder } = await worktree();
  const other = folderWithFile(path.join(root, "other"));
  rmSync(folder, { recursive: true });
  symlinkSync(other, folder);
  expect(await archive(id)).toMatchObject({ archivedAt: null, error: UNREADABLE });
  expect(existsSync(path.join(other, "file"))).toBe(true);
  expect(await archive(id, true)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(other)).toBe(false);
  expect(isLink(folder)).toBe(true);
});

test("a repository behind a link is kept without force", async () => {
  const { id, folder } = await worktree();
  rmSync(folder, { recursive: true });
  symlinkSync(repository, folder);
  const archived = await archive(id);
  expect(archived).toMatchObject({ error: null, removedDirectory: false });
  expect(archived.directoryLeftBehind?.reason).toContain("is a main working tree");
  expect(existsSync(path.join(repository, ".git"))).toBe(true);
});

test.each(["the repository", "the folder above it"])("%s behind a link is deleted by force", async (what) => {
  const { id, folder } = await worktree();
  const above = path.dirname(repository);
  rmSync(folder, { recursive: true });
  symlinkSync(what === "the repository" ? repository : above, folder);
  expect(await archive(id, true)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(repository)).toBe(false);
  expect(existsSync(above)).toBe(what === "the repository");
});

test("a link in a worktree goes without what is behind it", async () => {
  const { id, folder } = await worktree();
  const other = folderWithFile(path.join(root, "other"));
  symlinkSync(other, path.join(folder, "link"));
  expect(await archive(id, true)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(folder)).toBe(false);
  expect(existsSync(path.join(other, "file"))).toBe(true);
});

test("ignored files go without a warning", async () => {
  const { id, folder } = await worktree();
  writeFileSync(path.join(folder, ".env"), "KEY=value");
  const { results } = await client.inspectWorkspaceArchive([id]);
  expect(results).toEqual([{ workspaceId: id, warnings: [], error: null }]);
  expect(await archive(id)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(folder)).toBe(false);
});

test("a worktree that was made by hand next to one of Paseo is deleted by its path", async () => {
  const { folder } = await worktree();
  const byHand = path.join(path.dirname(folder), "by-hand");
  git(repository, "worktree", "add", "-q", "-b", "by-hand", byHand);
  writeFileSync(path.join(byHand, "new"), "text");
  expect(await archiveAt(byHand)).toMatchObject({
    success: false,
    error: { code: "NOT_ALLOWED", message: "1 file has uncommitted changes that will be deleted." },
  });
  rmSync(path.join(byHand, "new"));
  expect(await archiveAt(byHand)).toMatchObject({ success: true, removedDirectory: true });
  expect(existsSync(byHand)).toBe(false);
  expect(existsSync(folder)).toBe(true);
});

test.each(["folder", "repository"])("a %s next to a worktree is deleted by its path only by force", async (what) => {
  const { folder } = await worktree();
  const other = folderWithFile(path.join(path.dirname(folder), "other"));
  if (what === "repository") git(other, "init", "-q");
  expect(await archiveAt(other)).toMatchObject({ success: false, error: { code: "NOT_ALLOWED" } });
  expect(existsSync(path.join(other, "file"))).toBe(true);
  expect(await archiveAt(other, true)).toMatchObject({ success: true, removedDirectory: true });
  expect(existsSync(other)).toBe(false);
  expect(existsSync(folder)).toBe(true);
});

test("a path outside of Paseo's worktrees is refused, also through a link", async () => {
  const { folder } = await worktree();
  const near = path.dirname(folder);
  const other = folderWithFile(path.join(root, "other"));
  symlinkSync(other, path.join(near, "link"));
  symlinkSync(repository, path.join(near, "repository"));
  const byHand = path.join(root, "by-hand");
  git(repository, "worktree", "add", "-q", "-b", "by-hand", byHand);
  symlinkSync(byHand, path.join(near, "by-hand"));
  const outside = [
    ...["link", "repository", "by-hand"].map((name) => path.join(near, name)),
    ...[near, path.dirname(near), `${folder}/../..`, other, byHand, repository],
  ];
  for (const place of outside) {
    expect(await archiveAt(place, true), place).toMatchObject({
      success: false,
      error: { code: "NOT_ALLOWED", message: "Worktree is not a Paseo-owned worktree" },
    });
  }
  for (const kept of [folder, path.join(other, "file"), byHand, path.join(repository, ".git")]) {
    expect(existsSync(kept), kept).toBe(true);
  }
});
