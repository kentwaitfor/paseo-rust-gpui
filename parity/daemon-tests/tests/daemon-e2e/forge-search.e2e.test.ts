import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const ISSUES = "issue list";
const PULL_REQUESTS = "pr list";
const SIGNED_OUT = "To get started with GitHub CLI, please run:  gh auth login";

let ctx: DaemonTestContext;
let root: string;
let cwd: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "forge-search-")));
  cwd = path.join(root, "here");
  mkdirSync(cwd);
  const git = (...args: string[]) => execFileSync("git", args, { cwd });
  git("init", "-q", "-b", "main");
  git("remote", "add", "origin", "git@github.com:team/app.git");
  ctx = await createDaemonTestContext({ gh: true });
  ctx.daemon.gh.answer({ to: ISSUES, json: [issue(1, 1)] }, { to: PULL_REQUESTS, json: [pullRequest(2, 2)] });
}, 60_000);

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

const issue = (number: number, minute: number, more: object = {}) => ({
  number,
  title: `Number ${number}`,
  url: `https://github.com/team/app/issues/${number}`,
  state: "OPEN",
  body: "Some text",
  labels: [{ name: "bug" }, { name: "" }, {}],
  updatedAt: `2026-01-01T00:0${minute}:00Z`,
  ...more,
});
const pullRequest = (number: number, minute: number) =>
  issue(number, minute, { baseRefName: "main", headRefName: "work" });

const shown = (kind: string, number: number, minute: number) => ({
  ...issue(number, minute),
  labels: ["bug"],
  baseRefName: kind === "issue" ? null : "main",
  headRefName: kind === "issue" ? null : "work",
  kind,
  forge: "github",
});

const asked = (words: string) => {
  const calls = ctx.daemon.gh.calls().map(({ args }) => args);
  return calls.filter((args) => args.join(" ").startsWith(words));
};
/** What `gh` was asked to search for last, and the most that it may find. */
const last = (words: string) => {
  const args = asked(words).at(-1) ?? [];
  return [args[3], args.at(-1)];
};

const numbersOf = (items: unknown[]) => items.map((item) => (item as { number: number }).number);

type Search = Parameters<DaemonTestContext["client"]["searchForge"]>[0];

async function search(input: Partial<Search> = {}) {
  const { requestId: _, ...payload } = await ctx.client.searchForge({ cwd, query: "fix", ...input });
  return payload;
}

const numbers = async (input: Partial<Search> = {}) => numbersOf((await search(input)).items);

test("issues and pull requests are found together, the newest first", async () => {
  expect(await search()).toEqual({
    items: [shown("change_request", 2, 2), shown("issue", 1, 1)],
    authState: "authenticated",
    error: null,
  });
  const fields = "number,title,url,state,body,labels";
  const start = (kind: string) => [kind, "list", "--search", "fix", "--json"];
  expect(asked(ISSUES)).toEqual([[...start("issue"), `${fields},updatedAt`, "--limit", "20"]]);
  const more = `${fields},baseRefName,headRefName,updatedAt`;
  expect(asked(PULL_REQUESTS)).toEqual([[...start("pr"), more, "--limit", "20"]]);

  // Of the same age, or of none.
  const old = { updatedAt: "someday", body: null, labels: "none" };
  ctx.daemon.gh.answer({ to: ISSUES, json: [issue(3, 1, old), issue(4, 3), issue(5, 2)] });
  const { items } = await search({ query: "other" });
  expect(numbersOf(items)).toEqual([4, 5, 2, 3]);
  expect(items[3]).toMatchObject({ updatedAt: "someday", body: null, labels: [] });
}, 60_000);

test("only the kinds that the client wants are searched", async () => {
  expect(await numbers({ kinds: ["change_request"], limit: 5 })).toEqual([2]);
  expect(await numbers({ kinds: ["github-pr", "pr"], limit: 5 })).toEqual([2]);
  expect(last(PULL_REQUESTS)).toEqual(["fix", "5"]);
  expect(asked(ISSUES)).toEqual([]);
  expect(await numbers({ kinds: ["github-issue"] })).toEqual([1]);
  expect(await search({ kinds: [] })).toEqual({ items: [], authState: "authenticated", error: null });
  expect(asked(PULL_REQUESTS)).toHaveLength(1);
}, 60_000);

test("the address of a pull request stands for its number", async () => {
  const kinds: Search["kinds"] = ["issue"];
  await search({ kinds, query: " https://GitHub.com/team/other/pull/12/files#a " });
  expect(last(ISSUES)).toEqual(["12", "20"]);
  await search({ kinds, query: " https://example.com/team/app/pull/12 " });
  expect(last(ISSUES)).toEqual([" https://example.com/team/app/pull/12 ", "20"]);
}, 60_000);

test("a search counts for a while, until somebody asks for the newest state", async () => {
  expect(await numbers()).toEqual([2, 1]);
  ctx.daemon.gh.answer({ to: ISSUES, json: [] });
  expect(await numbers()).toEqual([2, 1]);
  await ctx.client.checkoutRefresh(cwd);
  expect(await numbers()).toEqual([2]);
}, 60_000);

test("a search that fails in part shows the rest", async () => {
  ctx.daemon.gh.answer({ to: ISSUES, fails: SIGNED_OUT });
  expect(await numbers()).toEqual([2]);
  // Paseo does not say that nothing could be read.
  ctx.daemon.gh.answer({ to: PULL_REQUESTS, fails: "HTTP 502: Bad Gateway" });
  const nothing = { items: [], authState: "authenticated", error: null };
  expect(await search({ query: "other" })).toEqual(nothing);
  // The failure was not kept.
  ctx.daemon.gh.answer({ to: PULL_REQUESTS, fails: SIGNED_OUT });
  expect(await search({ query: "other" })).toEqual({ ...nothing, authState: "unauthenticated" });
}, 60_000);

test("a folder without a code host has nothing to search", async () => {
  expect(await search({ cwd: root })).toEqual({ items: [], authState: "no_remote", error: null });
  expect(asked(ISSUES)).toEqual([]);
  // Older apps always ask GitHub.
  const { items } = await ctx.client.searchGitHub({ cwd: root, query: "fix" });
  expect(numbersOf(items)).toEqual([2, 1]);
}, 60_000);

test("older apps get the same with the names that they know", async () => {
  const older = async (query: string) => {
    const { requestId: _, ...payload } = await ctx.client.searchGitHub({ cwd, query });
    return payload;
  };
  expect(await older("fix")).toEqual({
    items: [shown("pr", 2, 2), shown("issue", 1, 1)],
    featuresEnabled: true,
    authState: "authenticated",
    githubFeaturesEnabled: true,
    error: null,
  });
  ctx.daemon.gh.answer({ to: ISSUES, fails: SIGNED_OUT }, { to: PULL_REQUESTS, fails: SIGNED_OUT });
  expect(await older("other")).toEqual({
    items: [],
    featuresEnabled: false,
    authState: "unauthenticated",
    githubFeaturesEnabled: false,
    error: null,
  });
}, 60_000);
