import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import http from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";

const PROTOCOL = "config get git_protocol --host github.com";
const LIST = "repo list";
const SEARCH = "search repos";
const NOT_FOUND = { requestId: expect.any(String), repositories: [] };

let ctx: DaemonTestContext;
let root: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "clone-repositories-")));
  // Only this machine is reached.
  ctx = await createDaemonTestContext({ gh: true, env: { GIT_ALLOW_PROTOCOL: "http" } });
  ctx.daemon.gh.answer({ to: PROTOCOL, text: "https" });
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

const asked = (words: string) => {
  const calls = ctx.daemon.gh.calls().map(({ args }) => args);
  return calls.filter((args) => args.join(" ").startsWith(words));
};

const about = (id: string | number, name: string, isPrivate = false) => ({
  id,
  name: name.split("/")[1],
  description: `About ${name}`,
  isPrivate,
  updatedAt: "2026-01-01T00:00:00Z",
  url: `https://github.com/${name}`,
});
const found = (id: number, name: string, isPrivate = false) => ({ ...about(id, name, isPrivate), fullName: name });
const shown = (id: string, name: string, visibility = "public") => ({
  id,
  name: name.split("/")[1],
  nameWithOwner: name,
  description: `About ${name}`,
  visibility,
  updatedAt: "2026-01-01T00:00:00Z",
  cloneUrl: `https://github.com/${name}`,
});

async function names(query: string, limit?: number) {
  const { repositories } = await ctx.client.searchGithubRepositories({ query, limit });
  return repositories.map(({ nameWithOwner }) => nameWithOwner);
}

test("without a query the user's own repositories are shown", async () => {
  const listed = { ...about(" R_1 ", "me/app"), nameWithOwner: " me/app ", sshUrl: " git@github.com:me/app.git " };
  ctx.daemon.gh.answer({ to: LIST, json: [{ ...listed, description: null }] });
  const expected = { ...shown("R_1", "me/app"), description: null };
  const answer = { requestId: expect.any(String), status: "success", available: true, error: null };
  expect(await ctx.client.searchGithubRepositories({ query: "  ", limit: 8 })).toEqual({
    ...answer,
    repositories: [expected],
  });
  const fields = "id,name,nameWithOwner,description,isPrivate,updatedAt,sshUrl,url";
  expect(asked(LIST)).toEqual([["repo", "list", "--json", fields, "--limit", "8"]]);

  ctx.daemon.gh.answer({ to: PROTOCOL, text: "SSH" });
  expect(await ctx.client.searchGithubRepositories({ query: "" })).toEqual({
    ...answer,
    repositories: [{ ...expected, cloneUrl: "git@github.com:me/app.git" }],
  });
  expect(asked(LIST)[1]?.at(-1)).toBe("20");
}, 60_000);

test("a search shows private repositories first", async () => {
  const general = [found(2, "a/public"), found(4, "me/also", true), found(3, "b/public")];
  ctx.daemon.gh.answer(
    { to: SEARCH, json: general },
    {
      to: "search repos app --json id,name,fullName,description,isPrivate,updatedAt,url --limit 3 --visibility=private",
      json: [found(1, "me/private", true), found(4, "me/also", true)],
    },
    { to: PROTOCOL, fails: "unknown key" },
  );
  const { repositories } = await ctx.client.searchGithubRepositories({ query: " app ", limit: 3 });
  expect(repositories).toEqual([
    shown("1", "me/private", "private"),
    shown("4", "me/also", "private"),
    shown("2", "a/public"),
  ]);
  const usual = ["--sort", "updated", "--order", "desc"];
  expect(asked(SEARCH).map((args) => args.slice(7)).sort()).toEqual([usual, ["--visibility=private"]].sort());

  // Who says what they want to see gets only that.
  const calls = asked(SEARCH).length;
  expect(await names("app -IS:Public")).toEqual(["me/also", "a/public", "b/public"]);
  expect(asked(SEARCH)).toHaveLength(calls + 1);
  await names("is:publicity");
  expect(asked(SEARCH)).toHaveLength(calls + 3);
}, 60_000);

test("a search that fails says why", async () => {
  ctx.daemon.gh.answer({ to: LIST, fails: "HTTP 502: Bad Gateway" });
  expect(await ctx.client.searchGithubRepositories({ query: "" })).toEqual({
    ...NOT_FOUND,
    status: "error",
    available: true,
    error: "HTTP 502: Bad Gateway",
  });
  ctx.daemon.gh.answer({ to: LIST, json: [{ ...about("1", "me/app"), nameWithOwner: "app", sshUrl: "" }] });
  const { error } = await ctx.client.searchGithubRepositories({ query: "" });
  expect(error).toBe("GitHub repository is missing owner identity: app");
  ctx.daemon.gh.answer({ to: LIST, fails: "To get started with GitHub CLI, please run:  gh auth login" });
  expect(await ctx.client.searchGithubRepositories({ query: "" })).toEqual({
    ...NOT_FOUND,
    status: "unauthenticated",
    available: false,
    error: "GitHub CLI is not authenticated. Run gh auth login on the host.",
  });
}, 60_000);

test("without gh the search says so", async () => {
  const other = await createDaemonTestContext();
  try {
    expect(await other.client.searchGithubRepositories({ query: "" })).toEqual({
      ...NOT_FOUND,
      status: "unavailable",
      reason: "gh_missing",
      available: false,
      error: "GitHub CLI (gh) is not installed or not in PATH",
    });
  } finally {
    await other.cleanup();
  }
}, 60_000);

test("a clone leaves nothing behind when it fails", async () => {
  const server = http.createServer((_, response) => response.writeHead(404).end());
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const targetDirectory = path.join(root, "new", "folder");
    const repo = `http://127.0.0.1:${(server.address() as AddressInfo).port}/team/app.git`;
    const failed = await ctx.client.cloneGithubProject({ repo: ` ${repo} `, targetDirectory: ` ${targetDirectory}/ ` });
    expect(failed).toMatchObject({ repo: "team/app", checkoutPath: path.join(targetDirectory, "app"), project: null });
    expect(failed.error).toContain(`Git command failed: git clone ${repo} ${targetDirectory}/.paseo-clone-`);
    expect(readdirSync(targetDirectory)).toEqual([]);
  } finally {
    server.close();
  }
}, 60_000);

test("a clone is refused if its name or its place is not right", async () => {
  const refused = async (repo: string, input: { cloneProtocol?: "https" | "ssh"; targetDirectory?: string } = {}) => {
    const answer = await ctx.client.cloneGithubProject({ repo, targetDirectory: root, ...input });
    expect(answer).toMatchObject({ project: null });
    return [answer.repo, answer.checkoutPath, answer.error];
  };
  const https = { cloneProtocol: "https" } as const;
  const form = "Repository must use owner/repo format or a git remote URL";
  expect(await refused("app", https)).toEqual(["app", null, form]);
  expect(await refused("a/b/c", https)).toEqual(["a/b/c", null, form]);
  expect(await refused("team/a+b", https)).toEqual(["team/a+b", null, "Repository contains invalid characters"]);
  const unclear = "Clone protocol is required for owner/repo repository names";
  expect(await refused("team/app")).toEqual(["team/app", null, unclear]);
  const outside = "Resolved checkout path must stay inside the target directory";
  expect(await refused("team/..", https)).toEqual(["team/..", path.dirname(root), outside]);

  writeFileSync(path.join(root, "app"), "");
  const there = path.join(root, "app");
  const taken = `Checkout path already exists: ${there}`;
  expect(await refused("team/app.git", https)).toEqual(["team/app", there, taken]);
  // The folder of the clone cannot be made.
  const locked = path.join(root, "locked");
  mkdirSync(locked, { mode: 0o555 });
  const nowhere = async (...parts: string[]) => {
    const targetDirectory = path.join(root, ...parts);
    const [name, checkoutPath, error] = await refused("team/app", { ...https, targetDirectory });
    expect([name, checkoutPath]).toEqual(["team/app", path.join(targetDirectory, "app")]);
    return error;
  };
  expect(await nowhere("app", "below")).toBe(`ENOTDIR: not a directory, stat '${there}/below'`);
  expect(await nowhere("app")).toBe(`EEXIST: file already exists, mkdir '${there}'`);
  expect(await nowhere("locked", "a", "b")).toBe(`EACCES: permission denied, mkdir '${locked}/a'`);
  expect(await nowhere("locked")).toContain(`EACCES: permission denied, mkdtemp '${locked}/.paseo-clone-`);
}, 60_000);

test("the folder of a clone is only for the user", async () => {
  const served = path.join(root, "served");
  mkdirSync(path.join(served, "app.git"), { recursive: true });
  const bare = path.join(served, "app.git");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: bare, stdio: "pipe", encoding: "utf8" }).trim();
  git("init", "-q", "--bare", "-b", "main");
  const person = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
  git("update-ref", "refs/heads/main", git(...person, "commit-tree", "-m", "one", git("hash-object", "-wt", "tree", "/dev/null")));
  git("update-server-info");
  const server = http.createServer((request, response) => {
    const file = path.join(served, new URL(request.url ?? "/", "http://localhost").pathname);
    if (!existsSync(file) || !statSync(file).isFile()) return void response.writeHead(404).end();
    response.end(execFileSync("cat", [file]));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const repo = `http://127.0.0.1:${(server.address() as AddressInfo).port}/app.git`;
    const target = path.join(root, "target");
    const { error, checkoutPath, project } = await ctx.client.cloneGithubProject({ repo, targetDirectory: target });
    expect(error).toBeNull();
    expect(project).toMatchObject({ projectRootPath: checkoutPath, projectKind: "git" });
    expect(statSync(path.join(target, "app")).mode & 0o777).toBe(0o700);
    expect(readdirSync(target)).toEqual(["app"]);
  } finally {
    server.close();
  }
}, 60_000);
