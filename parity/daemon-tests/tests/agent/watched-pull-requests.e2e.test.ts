import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { owner, type Tools } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const URL = "https://github.com/team/app/pull/7";
const LOOK = "api graphql -f query=query PaseoWatchedChangeRequests";
const LIMITS = { limit: 5000, remaining: 4999, resetAt: "2100-01-01T00:00:00Z" };
/** Up to 20 seconds until a look, 30 more for the news to collect, and some for the way to the agent. */
const NEWS = { timeout: 60_000, interval: 100 };

let home: string;
let ctx: DaemonTestContext;

beforeEach(async () => {
  home = await mkdtemp(path.join(os.tmpdir(), "watched-pull-requests-"));
  await start();
});

afterEach(async () => {
  await ctx.cleanup();
  await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
});

async function start(more: object = {}): Promise<void> {
  ctx = await createDaemonTestContext({ gh: true, paseoHomeRoot: home, workDir: path.join(home, "work") });
  ctx.daemon.gh.answer({ to: "api --hostname github.com --silent user" });
  say(more);
}

const page = (...nodes: object[]) => ({ nodes, pageInfo: { hasNextPage: false, endCursor: null } });

/** What GitHub says about the pull request from now on. */
function say(more: object): void {
  const pullRequest = {
    state: "OPEN",
    headRefOid: "abc",
    reviewDecision: null,
    statusCheckRollup: null,
    comments: page(),
    reviews: page(),
    reviewThreads: page(),
    timelineItems: { nodes: [] },
    ...more,
  };
  ctx.daemon.gh.answer({ to: LOOK, json: { data: { rateLimit: LIMITS, request0: { pullRequest } } } });
}

const looks = () => ctx.daemon.gh.calls().filter(({ args }) => args.join(" ").startsWith(LOOK));

function checks(state: string, conclusion: string | null) {
  const run = {
    __typename: "CheckRun",
    id: "run-1",
    databaseId: 1,
    name: "build",
    status: conclusion ? "COMPLETED" : "IN_PROGRESS",
    conclusion,
    detailsUrl: "https://example.com/runs/1",
    startedAt: "2026-01-01T00:00:00Z",
    completedAt: conclusion && "2026-01-01T00:01:00Z",
    checkSuite: { workflowRun: { databaseId: 1, workflow: { name: "CI" } } },
  };
  return { statusCheckRollup: { state, contexts: page(run) } };
}

async function agent(title: string): Promise<{ id: string; tools: Tools }> {
  const { id } = await ctx.client.createAgent({ provider: "codex", cwd: ctx.daemon.workDir, title });
  return { id, tools: await owner(ctx.daemon, id) };
}

const waitingOn = async (id: string) => (await ctx.client.fetchAgent(id))?.agent.waitingOn ?? 0;
const work = (id: string) => ctx.client.listAgentBackgroundWork(id);
const news = () => ctx.daemon.codex.prompts().filter((prompt) => prompt.includes("change request update"));

test("an agent gets the news about a pull request that it watches", async () => {
  say(checks("PENDING", null));
  const { id, tools } = await agent("Watcher");
  const other = await agent("Other");
  const begun = await tools.use("subscribe_change_request", { url: "https://GitHub.com/Team/App/pull/07?x=1#top" });
  const check = { id: "run-1", name: "build", state: "pending", url: "https://example.com/runs/1" };
  expect(begun).toEqual({
    url: URL,
    state: "open",
    headSha: "abc",
    checksState: "pending",
    checks: [check],
    reviewDecision: null,
    subscribed: true,
    stale: false,
  });
  expect(await tools.use("subscribe_change_request", { url: URL })).toEqual(begun);
  expect(await other.tools.use("subscribe_change_request", { url: URL })).toEqual(begun);
  expect(looks()).toHaveLength(1);
  expect(await work(id)).toEqual([
    {
      id: `daemon:change-request-watch:${URL}`,
      kind: "monitor",
      description: "team/app #7",
      startedAt: expect.any(String),
      canStop: true,
      stopToken: expect.any(String),
    },
  ]);
  expect(await waitingOn(id)).toBe(1);
  expect(await other.tools.use("unsubscribe_change_request", { url: `${URL}/` })).toEqual({ url: URL, removed: true });
  expect(await other.tools.use("unsubscribe_change_request", { url: URL })).toEqual({ url: URL, removed: false });
  expect(await waitingOn(other.id)).toBe(0);

  const comment = {
    id: "comment-1",
    url: `${URL}#issuecomment-1`,
    createdAt: "2026-01-01T00:02:00Z",
    updatedAt: "2026-01-01T00:02:00Z",
    lastEditedAt: null,
  };
  say({ ...checks("FAILURE", "FAILURE"), comments: page(comment) });
  await expect.poll(news, NEWS).toHaveLength(1);
  const text = [
    `Paseo change request update for ${URL}`,
    'Check failed on abc: "build" (https://example.com/runs/1)',
    `New comment: ${URL}#issuecomment-1`,
  ].join("\n");
  expect(news()[0]).toContain(text);

  // The end of the pull request ends the watch at once, and the news of it still comes.
  say({ ...checks("FAILURE", "FAILURE"), comments: page(comment), state: "MERGED" });
  await expect.poll(() => work(id), NEWS).toEqual([]);
  expect(news()).toHaveLength(1);
  await expect.poll(news, NEWS).toHaveLength(2);
  expect(news()[1]).toContain(`Paseo change request update for ${URL}\nChange request merged.`);
  expect(await waitingOn(id)).toBe(0);
  expect(await tools.use("subscribe_change_request", { url: URL })).toMatchObject({
    state: "merged",
    subscribed: false,
  });
}, 180_000);

test("a watch outlives the daemon until the user stops it or archives the agent", async () => {
  const stopped = await agent("Stopped");
  const archived = await agent("Archived");
  for (const { tools } of [stopped, archived]) await tools.use("subscribe_change_request", { url: URL });
  const [before] = await work(stopped.id);

  // The daemon sends what it knows before it ends, and the agent gets it from the next one.
  say({ ...checks("SUCCESS", "SUCCESS"), headRefOid: "def" });
  await vi.waitFor(() => expect(looks()).toHaveLength(2), NEWS);
  expect(news()).toEqual([]);
  await ctx.cleanup();
  await start({ ...checks("SUCCESS", "SUCCESS"), headRefOid: "def" });
  await expect.poll(news, NEWS).toHaveLength(2);
  for (const text of news()) expect(text).toContain("Checks passed on def.");

  const [after] = await work(stopped.id);
  expect(after).toEqual({ ...before, stopToken: expect.any(String) });
  expect(after!.stopToken).not.toBe(before!.stopToken);
  const stop = (stopToken: string) =>
    ctx.client.stopAgentBackgroundWork(stopped.id, { ...after!, stopToken });
  await expect(stop(before!.stopToken!)).rejects.toThrow("Background work is no longer available to stop");
  await stop(after!.stopToken!);
  expect(await work(stopped.id)).toEqual([]);

  await ctx.client.archiveAgent(archived.id);
  const count = looks().length;
  // Nobody watches it any more, so nobody looks.
  await new Promise((resolve) => setTimeout(resolve, 21_000));
  expect(looks()).toHaveLength(count);
  const tools = await owner(ctx.daemon, stopped.id);
  expect(await tools.use("unsubscribe_change_request", { url: URL })).toEqual({ url: URL, removed: false });
}, 180_000);

test("an agent that watches a pull request is not done for its followers", async () => {
  const lead = await agent("Lead");
  const helper = await agent("Helper");
  await helper.tools.use("subscribe_change_request", { url: URL });
  await lead.tools.use("subscribe_agent", { agentId: helper.id });
  await ctx.client.sendAgentMessage(helper.id, "Say hello.");
  await ctx.client.waitForFinish(helper.id, 10_000);
  const told = () => ctx.daemon.codex.prompts().filter((prompt) => prompt.includes(helper.id));
  // The letter would take up to two seconds.
  await new Promise((resolve) => setTimeout(resolve, 3_000));
  expect(told()).toEqual([]);
  expect(await waitingOn(lead.id)).toBe(1);
  await helper.tools.use("unsubscribe_change_request", { url: URL });
  await expect.poll(told, NEWS).toHaveLength(1);
}, 90_000);

test("an agent hears why it cannot watch something", async () => {
  const { id, tools } = await agent("Watcher");
  const refused = async (url: string) => {
    const result = await tools.call("subscribe_change_request", { url });
    expect(result.isError).toBe(true);
    return result.content[0]!.text;
  };
  const other = "Enter a supported change request URL.";
  expect(await refused("not a url")).toBe(other);
  expect(await refused("ftp://github.com/team/app/pull/7")).toBe(other);
  expect(await refused("https://user:pass@example.com/team/app/pull/7")).toBe(other);
  expect(await refused("https://github.com/team/app/issues/7")).toBe("Enter a GitHub pull request URL.");
  expect(await refused("https://code.example.com/team/app/pull/7")).toBe(
    "Could not recognize a supported forge for host code.example.com. " +
      "Authenticate the forge CLI for this host first.",
  );
  expect(looks()).toEqual([]);
  const missing = { path: ["request0", "pullRequest"], type: "NOT_FOUND", message: "Could not resolve" };
  ctx.daemon.gh.answer({
    to: LOOK,
    json: { data: { rateLimit: LIMITS, request0: { pullRequest: null } }, errors: [missing] },
  });
  expect(await refused(URL)).toBe(`Could not read ${URL}.`);
  expect(await waitingOn(id)).toBe(0);
}, 60_000);
