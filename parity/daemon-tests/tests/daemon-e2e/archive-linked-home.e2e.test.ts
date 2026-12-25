// Archiving a workspace must not delete a folder in which another one works, also if each knows it by another path.
// This is our own test. It compares the port with Paseo 0.22.4.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let root: string;
let ctx: DaemonTestContext | null = null;
let client: DaemonClient | null = null;

/** The path of the home that the daemon is told. */
const home = () => path.join(root, "home");
/** Where the home really is. */
const disk = () => path.join(root, "disk");

beforeEach(() => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "linked-home-")));
});

afterEach(async () => {
  await stop();
  rmSync(root, { recursive: true, force: true });
});

async function start(paseoHomeRoot: string): Promise<DaemonClient> {
  ctx = await createDaemonTestContext({ paseoHomeRoot, workDir: path.join(root, "work") });
  client = new DaemonClient({
    url: ctx.daemon.url,
    capabilities: { [CLIENT_CAPS.workspaceArchiveWarnings]: true, [CLIENT_CAPS.projectlessWorkspaces]: true },
  });
  await client.connect();
  return client;
}

async function stop(): Promise<void> {
  await client?.close();
  await ctx?.cleanup();
  [client, ctx] = [null, null];
}

type Source = Parameters<DaemonClient["createWorkspace"]>[0]["source"];

async function create(on: DaemonClient, source: Source): Promise<{ id: string; folder: string }> {
  const { workspace, error } = await on.createWorkspace({ source });
  if (!workspace?.workspaceDirectory) throw new Error(error ?? "There is no workspace");
  return { id: workspace.id, folder: workspace.workspaceDirectory };
}

/** Opens a workspace in a new folder below `folder`, by its real path. */
async function openBelow(on: DaemonClient, folder: string): Promise<{ id: string; folder: string; file: string }> {
  const below = path.join(realpathSync(folder), "below");
  mkdirSync(below);
  const file = path.join(below, "work.txt");
  writeFileSync(file, "not saved anywhere else\n");
  const opened = await create(on, { kind: "directory", path: below });
  expect(opened.folder).toBe(below);
  return { ...opened, file };
}

function makeRepository(): string {
  const repository = path.join(root, "repository");
  const git = (...args: string[]) => execFileSync("git", ["-C", repository, ...args], { stdio: "pipe" });
  mkdirSync(repository);
  git("init", "-q", "-b", "main");
  git("-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "First");
  return repository;
}

test("a folder that Paseo made stays while another workspace knows it by its real path", async () => {
  mkdirSync(disk());
  symlinkSync(disk(), home());
  const daemon = await start(home());
  const one = await create(daemon, { kind: "managed_directory" });
  const other = await openBelow(daemon, one.folder);

  const archived = await daemon.archiveWorkspace(one.id, undefined, { force: true });
  expect(archived.error).toBeNull();
  expect(archived.archivedAt).toBeTruthy();
  expect(archived.removedDirectory).toBe(false);
  expect(existsSync(other.file)).toBe(true);
}, 60_000);

test("a worktree stays while another workspace knows it by the path of a copied home", async () => {
  const repository = makeRepository();
  const first = await start(home());
  const tree = await create(first, { kind: "worktree", cwd: repository, worktreeSlug: "tree", baseBranch: "main" });
  await stop();
  // The home moves to another disk, and a link keeps its old path working.
  cpSync(home(), disk(), { recursive: true, verbatimSymlinks: true });
  renameSync(home(), path.join(root, "before"));
  symlinkSync(disk(), home());

  const daemon = await start(disk());
  const other = await openBelow(daemon, tree.folder);
  expect(other.folder.startsWith(tree.folder)).toBe(false);

  const archived = await daemon.archiveWorkspace(tree.id, undefined, { force: true });
  expect(archived.error).toBeNull();
  expect(archived.archivedAt).toBeTruthy();
  expect(archived.removedDirectory).toBe(false);
  expect(existsSync(other.file)).toBe(true);
}, 60_000);
