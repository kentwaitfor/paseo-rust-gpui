import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let root: string;
/** The repository on the server, the folder of somebody else, and that of the user. */
let shared: string;
let theirs: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "background-fetch-")));
  [shared, theirs, cwd] = ["shared", "theirs", "repo"].map((name) => path.join(root, name)) as [string, string, string];
  git(root, "init", "-q", "--bare", "-b", "main", shared);
  git(root, "clone", "-q", shared, theirs);
  publish("one");
  git(root, "clone", "-q", shared, cwd);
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

/** Somebody else sends a commit to the server. */
function publish(name: string): void {
  git(theirs, "commit", "-q", "--allow-empty", "-m", name);
  git(theirs, "push", "-q", "origin", "HEAD:main");
}

const newest = (folder = cwd) => git(folder, "log", "-1", "--format=%s", "origin/main");

/** Opens a folder as an app does that shows it. */
async function show(folder = cwd): Promise<string> {
  const { workspace } = await ctx.client.openProject(folder);
  await ctx.client.fetchWorkspaces({ subscribe: {} });
  await ctx.client.getCheckoutStatus(folder);
  return workspace!.id;
}

test("new commits of others arrive without a request", async () => {
  publish("two");
  git(theirs, "push", "-q", "origin", "HEAD:topic");
  const id = await show();
  const behind = async () => {
    const { entries } = await ctx.client.fetchWorkspaces();
    return entries.find((workspace) => workspace.id === id)?.gitRuntime?.behindOfOrigin;
  };
  await expect.poll(behind, { timeout: 15_000 }).toBe(1);
  expect(newest()).toBe("two");
  expect(git(cwd, "rev-parse", "origin/topic")).toBe(git(theirs, "rev-parse", "HEAD"));
  // The user's own branch and files stay as they are.
  expect(git(cwd, "log", "-1", "--format=%s")).toBe("one");
  expect(existsSync(path.join(cwd, ".git", "FETCH_HEAD"))).toBe(false);
}, 60_000);

test("a remote that is added later is fetched, too", async () => {
  git(cwd, "remote", "remove", "origin");
  await show();
  await expect.poll(async () => (await ctx.client.getCheckoutStatus(cwd)).remoteUrl).toBeNull();
  git(cwd, "remote", "add", "origin", shared);
  await expect.poll(() => git(cwd, "branch", "-r"), { timeout: 15_000 }).toBe("origin/main");
}, 60_000);

test("a remote that wants the user to sign in is asked again only after the user did something", async () => {
  publish("two");
  const [calls, server] = [path.join(root, "calls"), path.join(root, "server")];
  const answer = (what: string) => writeFileSync(server, `echo call >> '${calls}'\n${what}\n`);
  const count = () => (existsSync(calls) ? readFileSync(calls, "utf8").split("\n").length - 1 : 0);
  answer("echo 'git@example.com: Permission denied (publickey).' >&2; exit 255");
  git(cwd, "config", "remote.origin.uploadpack", `sh '${server}'`);
  await show();
  await expect.poll(count, { timeout: 15_000 }).toBe(1);
  expect(newest()).toBe("one");

  answer('exec git upload-pack "$@"');
  writeFileSync(path.join(cwd, "file.txt"), "one\n");
  const isDirty = async () => (await ctx.client.getCheckoutStatus(cwd)).isDirty;
  await expect.poll(isDirty, { timeout: 15_000 }).toBe(true);
  expect([count(), newest()]).toEqual([1, "one"]);
  await ctx.client.checkoutRefresh(cwd);
  await expect.poll(() => newest(), { timeout: 15_000 }).toBe("two");
  expect(count()).toBe(2);
}, 60_000);

test("a remote that wants the user to sign in is also asked again after an agent pushed", async () => {
  publish("two");
  const [calls, server] = [path.join(root, "calls"), path.join(root, "server")];
  const answer = (what: string) => writeFileSync(server, `echo call >> '${calls}'\n${what}\n`);
  const count = () => (existsSync(calls) ? readFileSync(calls, "utf8").split("\n").length - 1 : 0);
  answer("echo 'git@example.com: Permission denied (publickey).' >&2; exit 255");
  git(cwd, "config", "remote.origin.uploadpack", `sh '${server}'`);
  const workspaceId = await show();
  await expect.poll(count, { timeout: 15_000 }).toBe(1);
  answer('exec git upload-pack "$@"');
  const agent = await ctx.client.createAgent({ provider: "codex", cwd, workspaceId, title: "agent" });
  const run = async (command: string) => {
    await ctx.client.sendMessage(agent.id, `run: ${command}`);
    await ctx.client.waitForFinish(agent.id, 15_000);
  };
  await run("echo git status");
  await new Promise((resolve) => setTimeout(resolve, 3_000));
  expect([count(), newest()]).toEqual([1, "one"]);
  await run("echo git push");
  await expect.poll(() => newest(), { timeout: 15_000 }).toBe("two");
  expect(count()).toBe(2);
}, 60_000);
