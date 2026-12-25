// What archiving deletes if something else stands where Paseo keeps a worktree. The port copies Paseo 0.22.4 here on
// purpose, although it can delete what Paseo did not make: see issues 312, 313 and 316. Everything is in a temporary
// folder.
import { execFileSync } from "node:child_process";
import {
  cpSync,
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

/** Every call makes another workspace. */
async function opened(folder: string) {
  const { workspace, error } = await client.createWorkspace({ source: { kind: "directory", path: folder } });
  if (!workspace) throw new Error(error ?? "no workspace");
  return workspace.id;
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

test("a worktree that was made by hand next to one of Paseo goes with its last workspace", async () => {
  const { folder } = await worktree();
  const byHand = path.join(path.dirname(folder), "by-hand");
  git(repository, "worktree", "add", "-q", "-b", "by-hand", byHand);
  const [first, second] = [await opened(byHand), await opened(byHand)];
  expect(await archive(first)).toMatchObject({ error: null, removedDirectory: false });
  expect(existsSync(byHand)).toBe(true);
  writeFileSync(path.join(byHand, "new"), "text");
  expect(await archive(second)).toMatchObject({
    archivedAt: null,
    error: "1 file has uncommitted changes that will be deleted.",
  });
  expect(existsSync(path.join(byHand, "new"))).toBe(true);
  rmSync(path.join(byHand, "new"));
  expect(await archive(second)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(byHand)).toBe(false);
  expect(existsSync(folder)).toBe(true);
});

test.each(["a link", "a link above it", "other upper and lower case"])(
  "a worktree goes with a workspace that was opened by %s",
  async (spelling) => {
    // Paseo runs these where the workspace is, and checks first that this is in the worktree.
    const teardown = `touch '${path.join(root, "ran")}'`;
    writeFileSync(path.join(repository, "paseo.json"), JSON.stringify({ worktree: { teardown } }));
    git(repository, "add", ".");
    commit("teardown");
    const { id, folder } = await worktree();
    const link = path.join(root, "link");
    let other = path.join(path.dirname(folder), "MADE");
    if (spelling === "a link") {
      symlinkSync(folder, link);
      other = link;
    } else if (spelling === "a link above it") {
      symlinkSync(path.dirname(folder), link);
      other = path.join(link, path.basename(folder));
    }
    // Not every file system takes this for the same folder.
    if (!existsSync(other)) return;
    const last = await opened(other);
    expect(await archive(id)).toMatchObject({ error: null, removedDirectory: false });
    rmSync(path.join(root, "ran"));
    expect(await archive(last)).toMatchObject({ error: null, removedDirectory: true });
    expect(existsSync(folder)).toBe(false);
    expect(existsSync(path.join(root, "ran"))).toBe(true);
  },
);

test.each(["worktrees", "links"])("a worktree that was made by hand and opened by a link in `%s`", async (name) => {
  const { folder } = await worktree();
  const byHand = path.join(path.dirname(folder), "by-hand");
  git(repository, "worktree", "add", "-q", "-b", "by-hand", byHand);
  const link = path.join(root, name, "link");
  mkdirSync(path.dirname(link));
  symlinkSync(byHand, link);
  // Paseo only looks for the name in the path that was opened.
  const goes = name === "worktrees";
  expect(await archive(await opened(link))).toMatchObject({ error: null, removedDirectory: goes });
  expect(existsSync(byHand)).toBe(!goes);
  expect(existsSync(folder)).toBe(true);
});

test("a repository of its own next to a worktree goes with its workspace only by force", async () => {
  const { folder } = await worktree();
  const near = path.dirname(folder);
  const [one, other] = ["one", "other"].map((name) => path.join(near, name));
  for (const copy of [one, other]) git(repository, "clone", "-q", repository, copy);
  const kept = await archive(await opened(one));
  expect(kept).toMatchObject({ error: null, removedDirectory: false });
  expect(kept.directoryLeftBehind?.reason).toContain("is a main working tree");
  expect(existsSync(path.join(one, ".git"))).toBe(true);
  expect(await archive(await opened(other), true)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(other)).toBe(false);
});

test("a folder without Git next to a worktree stays, also by force", async () => {
  const { folder } = await worktree();
  const other = folderWithFile(path.join(path.dirname(folder), "other"));
  expect(await archive(await opened(other), true)).toMatchObject({ error: null, removedDirectory: false });
  expect(existsSync(path.join(other, "file"))).toBe(true);
});

test("a worktree that was made by hand elsewhere stays, unless it has Paseo's note", async () => {
  const { folder } = await worktree();
  const [plain, noted, copy] = ["plain", "noted", "copy"].map((name) => path.join(root, name));
  for (const made of [plain, noted]) git(repository, "worktree", "add", "-q", "--detach", made);
  const note = (name: string) => path.join(repository, ".git", "worktrees", name, "paseo");
  cpSync(note(path.basename(folder)), note("noted"), { recursive: true });
  // Git doesn't know a copy of a whole worktree.
  cpSync(folder, copy, { recursive: true });
  for (const kept of [plain, copy]) {
    expect(await archive(await opened(kept), true), kept).toMatchObject({ error: null, removedDirectory: false });
    expect(existsSync(path.join(kept, ".git")), kept).toBe(true);
  }
  expect(await archive(await opened(noted))).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(noted)).toBe(false);
  expect(existsSync(folder)).toBe(true);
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

test("a setup that still runs is stopped before its worktree is deleted by its path", async () => {
  const [begun, ended] = [path.join(root, "begun"), path.join(root, "ended")];
  const setup = [`touch '${begun}'; sleep 3; touch '${ended}'`];
  writeFileSync(path.join(repository, "paseo.json"), JSON.stringify({ worktree: { setup } }));
  git(repository, "add", ".");
  commit("setup");
  const { folder } = await worktree();
  await expect.poll(() => existsSync(begun), { timeout: 10_000 }).toBe(true);
  expect(await archiveAt(folder)).toMatchObject({ error: null, removedDirectory: true });
  expect(existsSync(folder)).toBe(false);
  await new Promise((resolve) => setTimeout(resolve, 4_000));
  expect(existsSync(ended)).toBe(false);
}, 30_000);
