import { afterEach, beforeEach, expect, test } from "vitest";
import { existsSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { git } from "../../support/git-work.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let base: string;

beforeEach(async () => {
  ctx = await createDaemonTestContext({ claude: true });
  base = realpathSync(ctx.daemon.workDir);
});

afterEach(() => ctx?.cleanup());

function folder(name: string) {
  const made = path.join(base, name);
  mkdirSync(made, { recursive: true });
  return made;
}

test("a project is added once, without a workspace", async () => {
  const plain = folder("plain");
  const added = await ctx.client.addProject(plain);
  expect(added).toMatchObject({ error: null, project: { projectRootPath: plain, projectDisplayName: "plain", projectKind: "non_git" } });
  expect((await ctx.client.addProject(`${plain}/`)).project?.projectId).toBe(added.project!.projectId);

  const listed = await ctx.client.fetchWorkspaces();
  expect(listed.entries).toEqual([]);
  expect(listed.emptyProjects?.map((project) => project.projectId)).toEqual([added.project!.projectId]);
});

test("a folder that is not there is named as it was given", async () => {
  for (const cwd of ["", "not-there"]) {
    const error = `Directory not found: ${cwd}`;
    expect(await ctx.client.addProject(cwd)).toMatchObject({ project: null, error, errorCode: "directory_not_found" });
    expect(await ctx.client.openProject(cwd)).toMatchObject({ workspace: null, error });
  }
});

test("a folder is made for a new project", async () => {
  const made = await ctx.client.createProjectDirectory({ parentPath: `  ${base}  `, name: "new" });
  expect(made).toMatchObject({ directoryPath: path.join(base, "new"), error: null, errorCode: null });
  expect(made.project?.projectRootPath).toBe(path.join(base, "new"));
});

test.each([
  ["", "invalid_name", "Directory name cannot be empty"],
  [" a", "invalid_name", "Directory name cannot start or end with whitespace"],
  ["..", "invalid_name", "Directory name cannot be . or .."],
  ["a/b", "invalid_name", "Directory name must be a single name without path separators"],
  ["c:x", "invalid_name", "Directory name cannot be an absolute path"],
  ["there", "directory_exists", "Directory already exists: BASE/there"],
  ["n".repeat(300), "filesystem_error", `Failed to create directory: ENAMETOOLONG: name too long, mkdir 'BASE/${"n".repeat(300)}'`],
])("no folder is made for the name %j", async (name, errorCode, error) => {
  folder("there");
  const refused = await ctx.client.createProjectDirectory({ parentPath: base, name });
  expect(refused).toMatchObject({ project: null, errorCode, error: error.replace("BASE", base) });
});

test("no folder stays behind if it cannot be a project", async () => {
  const parentPath = path.join(ctx.daemon.paseoHome, "workspaces");
  mkdirSync(parentPath, { recursive: true });
  const refused = await ctx.client.createProjectDirectory({ parentPath, name: "wks_0123456789abcdef" });
  expect(refused).toMatchObject({ project: null, errorCode: "registration_failed" });
  expect(existsSync(path.join(parentPath, "wks_0123456789abcdef"))).toBe(false);
});

test("a project that is opened again comes with the lines that changed there", async () => {
  const { client } = ctx;
  await client.fetchWorkspaces({ subscribe: {} });
  const origin = folder("origin.git");
  git(origin, ["init", "-q", "--bare", "-b", "main"]);
  const cwd = folder("repository");
  git(cwd, ["init", "-q", "-b", "main"]);
  writeFileSync(path.join(cwd, "a.txt"), "one\ntwo\n");
  git(cwd, ["add", "-A"]);
  git(cwd, ["-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-q", "-m", "First"]);
  git(cwd, ["remote", "add", "origin", origin]);
  git(cwd, ["push", "-q", "-u", "origin", "main"]);
  const first = await client.openProject(cwd);
  expect(first.workspace?.diffStat).toBeNull();
  writeFileSync(path.join(cwd, "a.txt"), "three\n");
  const diffStat = { additions: 1, deletions: 2 };
  await expect.poll(async () => (await client.fetchWorkspaces()).entries[0]?.diffStat, { timeout: 15_000 }).toEqual(diffStat);
  const again = (await client.openProject(cwd)).workspace;
  expect(again).toMatchObject({ id: first.workspace?.id, diffStat });
  expect(again?.gitRuntime).toBeUndefined();
}, 30_000);

test("a project gets a name of its own, and its workspaces show it", async () => {
  const { workspace } = await ctx.client.openProject(folder("plain"));
  const names = async () => {
    const { entries } = await ctx.client.fetchWorkspaces();
    return entries.map((entry) => [entry.projectDisplayName, entry.projectCustomName]);
  };
  await ctx.client.renameProject(workspace!.projectId!, "  My project  ");
  expect(await names()).toEqual([["My project", "My project"]]);
  await ctx.client.renameProject(workspace!.projectId!, "   ");
  expect(await names()).toEqual([["plain", null]]);
  await expect(ctx.client.renameProject("prj_unknown", "Name")).rejects.toThrow("Project not found");
});

test("folders where agents worked are suggested as projects, by repository", async () => {
  const repository = folder("repository");
  const below = folder("repository/below");
  writeFileSync(path.join(below, "file"), "text");
  const git = (...args: string[]) => execFileSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.com", ...args], { cwd: repository });
  git("init", "-q", "-b", "main");
  git("add", "-A");
  git("commit", "-q", "-m", "first");
  git("worktree", "add", "-q", path.join(base, "side"), "-b", "side");
  const plain = folder("plain");
  const gone = folder("gone");
  for (const cwd of [plain, gone, repository, below, path.join(base, "side")]) {
    const agent = await ctx.client.createAgent({ provider: "claude", cwd });
    await ctx.client.sendMessage(agent.id, "hello");
    await ctx.client.waitForFinish(agent.id, 20_000);
  }
  rmSync(gone, { recursive: true });
  const suggested = async (options = {}) => {
    const { suggestions } = await ctx.client.listProjectSuggestions({ providers: ["claude"], ...options });
    return suggestions.map((one) => [one.rootPath, one.displayName, one.sessionCount, one.providerIds]);
  };
  expect(await suggested()).toEqual([]);

  for (const project of (await ctx.client.listProjects()).projects) {
    await ctx.client.removeProject(project.projectId, { force: true });
  }
  const first = [repository, "repository", 3, ["claude"]];
  expect(await suggested()).toEqual([first, [plain, "plain", 1, ["claude"]]]);
  expect(await suggested({ limit: 1 })).toEqual([first]);
  await expect(suggested({ since: "yesterday" })).rejects.toThrow("Invalid since timestamp: yesterday");
}, 90_000);
