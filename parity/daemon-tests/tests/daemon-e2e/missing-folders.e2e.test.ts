import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
/** One that shows workspaces without a project, as Paseo's own apps do. */
let client: DaemonClient;
let root: string;
let home: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "missing-folders-")));
  home = path.join(root, "home");
  mkdirSync(home);
  await start();
}, 60_000);

afterEach(async () => {
  await stop();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

async function start() {
  ctx = await createDaemonTestContext({ paseoHomeRoot: home });
  client = new DaemonClient({
    url: ctx.daemon.url,
    capabilities: { [CLIENT_CAPS.projectlessWorkspaces]: true },
  });
  await client.connect();
}

async function stop() {
  await client.close();
  await ctx.cleanup();
}

function repository(name: string): string {
  const cwd = path.join(root, name);
  execFileSync("git", ["init", "-q", "-b", "main", cwd]);
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
  execFileSync("git", [...person, "commit", "-q", "--allow-empty", "-m", "one"], { cwd });
  return cwd;
}

async function inFolder(cwd: string) {
  const { workspace, error } = await client.openProject(cwd);
  expect(error).toBeNull();
  return { id: workspace!.id, folder: cwd };
}

async function inWorktree(cwd: string, name: string) {
  const { workspace, error } = await client.createPaseoWorktree({ cwd, worktreeSlug: name });
  expect(error).toBeNull();
  return { id: workspace!.id, folder: workspace!.workspaceDirectory! };
}

async function alone(title: string) {
  const { workspace } = await client.createWorkspace({ source: { kind: "managed_directory" }, title });
  return { id: workspace!.id, folder: workspace!.workspaceDirectory! };
}

const remove = (folder: string) => rmSync(folder, { recursive: true });

test("workspaces whose folders are gone are archived when the daemon starts", async () => {
  const [cwd, away] = [repository("here"), repository("away")];
  const [here, elsewhere] = [await inFolder(cwd), await inFolder(away)];
  const names = ["kept", "deleted", "replaced"] as const;
  const [kept, deleted, replaced] = await Promise.all(names.map((name) => inWorktree(cwd, name)));
  const unreachable = await inWorktree(away, "unreachable");
  const [left, lost] = [await alone("left"), await alone("lost")];
  const agent = await client.createAgent({
    provider: "codex",
    cwd: deleted!.folder,
    workspaceId: deleted!.id,
    title: "agent",
  });
  await stop();

  for (const { folder } of [deleted!, replaced!, unreachable, lost]) remove(folder);
  writeFileSync(replaced!.folder, "not a folder");
  // As if its disk were not there.
  renameSync(away, `${away}-moved`);

  await start();
  const stays = [here, elsewhere, kept!, unreachable, left].map((one) => one.id).sort();
  await vi.waitFor(async () => {
    const { entries } = await client.fetchWorkspaces();
    expect(entries.map((entry) => entry.id).sort()).toEqual(stays);
  }, 20_000);
  expect(existsSync(replaced!.folder)).toBe(true);
  const { entries } = await client.fetchAgents({ filter: { includeArchived: true } });
  const found = entries.find((entry) => entry.agent.id === agent.id);
  expect(found && { archivedAt: found.agent.archivedAt ?? null }).toEqual({ archivedAt: null });
}, 90_000);
