// Written for the port. Paseo 0.22.4 tests its classes for this, in packages/server/src/services/. Here a stand-in for
// `tea` says what Gitea and Forgejo say.
import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { owner, type Tools } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

/** Up to 20 seconds until a look, 30 more for the news to collect, and some for the way to the agent. */
const NEWS = { timeout: 60_000, interval: 100 };

let home: string;
let ctx: DaemonTestContext;

beforeEach(async () => {
  home = await mkdtemp(path.join(os.tmpdir(), "watched-gitea-requests-"));
  const programs = { gh: true, glab: true, tea: true };
  ctx = await createDaemonTestContext({ ...programs, paseoHomeRoot: home, workDir: path.join(home, "work") });
  const json = [
    { name: "berg", url: "https://codeberg.org" },
    { name: "root", url: "https://code.example.com:3000/" },
    { name: "below", url: "https://code.example.com:3000/git/" },
  ];
  ctx.daemon.tea.answer({ to: "login list -o json", json });
});

afterEach(async () => {
  await ctx.cleanup();
  await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
});

/** From now on, the host answers a request that begins so with this. */
function answer(to: string, body: unknown, head = "200 OK", ...headers: string[]): void {
  const lines = [`HTTP/1.1 ${head}`, "Content-Type: application/json", ...headers, "", JSON.stringify(body)];
  ctx.daemon.tea.answer({ to, text: lines.join("\r\n") });
}

interface Place {
  url: string;
  api: string;
}

const CLOUD: Place = { url: "https://codeberg.org/team/app/pulls/7", api: "api --login berg -i repos/team/app" };
const RUN = "https://codeberg.org/team/app/actions/runs/11";

function say(more: object = {}, { url, api }: Place = CLOUD): void {
  answer(`${api}/pulls/7`, { number: 7, state: "open", html_url: url, head: { sha: "abc" }, ...more });
  answer(`${api}/pulls/7/reviews`, []);
  answer(`${api}/issues/7/comments`, []);
  answer(`${api}/commits/abc/status`, { statuses: null });
  answer(`${api}/actions/tasks`, { message: "Not Found" }, "404 Not Found");
}

const statuses = (...all: object[]) => answer(`${CLOUD.api}/commits/abc/status`, { statuses: all });
const looks = () => ctx.daemon.tea.calls().filter(({ args }) => args.join(" ") === `${CLOUD.api}/pulls/7`);

async function agent(title: string): Promise<{ id: string; tools: Tools }> {
  const { id } = await ctx.client.createAgent({ provider: "codex", cwd: ctx.daemon.workDir, title });
  return { id, tools: await owner(ctx.daemon, id) };
}

const work = (id: string) => ctx.client.listAgentBackgroundWork(id);
const news = () => ctx.daemon.codex.prompts().filter((prompt) => prompt.includes("change request update"));

test("an agent gets the news about a pull request on Codeberg that it watches", async () => {
  const { url, api } = CLOUD;
  say();
  statuses({ id: 21, status: "pending", context: "build", target_url: "https://example.com/21" });
  const { id, tools } = await agent("Watcher");
  const other = await agent("Other");
  const same = "https://Codeberg.org/Team/App/pulls/07/files?x=1#top";
  const begun = await tools.use("subscribe_change_request", { url: same });
  expect(begun).toEqual({
    url,
    state: "open",
    headSha: "abc",
    checksState: "pending",
    checks: [{ id: "status:21", name: "build", state: "pending", url: "https://example.com/21" }],
    reviewDecision: null,
    subscribed: true,
    stale: false,
  });
  expect(await other.tools.use("subscribe_change_request", { url })).toEqual(begun);
  expect(looks()).toHaveLength(1);
  expect(await other.tools.use("unsubscribe_change_request", { url })).toEqual({ url, removed: true });
  expect(await work(id)).toMatchObject([{ id: `daemon:change-request-watch:${url}`, description: "team/app #7" }]);

  statuses({ id: 22, status: "failure", context: "build", target_url: "https://example.com/22" });
  answer(`${api}/issues/7/comments`, [{ id: 31, html_url: `${url}#issuecomment-31` }]);
  answer(`${api}/pulls/7/reviews`, [
    { id: 32, state: "APPROVED", comments_count: 1 },
    { id: 34, state: "PENDING", comments_count: 1 },
  ]);
  answer(`${api}/pulls/7/reviews/32/comments`, [{ id: 33 }]);
  await expect.poll(news, NEWS).toHaveLength(1);
  const [text] = news();
  for (const line of [
    `Paseo change request update for ${url}`,
    'Check failed on abc: "build" (https://example.com/22)',
    `New comment: ${url}#issuecomment-31`,
    `${url}#pullrequestreview-32`,
    `${url}#issuecomment-33`,
  ]) {
    expect(text).toContain(line);
  }
  expect(text).not.toContain("pullrequestreview-34");

  say({ state: "closed", merged: true });
  await expect.poll(() => work(id), NEWS).toEqual([]);
  await expect.poll(news, NEWS).toHaveLength(2);
  expect(news()[1]).toContain(`Paseo change request update for ${url}\nChange request merged.`);
}, 180_000);

test("a job of an action counts once, also if the host tells it twice", async () => {
  const { url, api } = CLOUD;
  say();
  statuses(
    { id: 1, status: "failure", context: "CI / test", description: "Failing after 5s", target_url: `${RUN}/jobs/0` },
    { id: 2, status: "failure", context: "lint", target_url: "https://example.com/lint" },
  );
  const task = { id: 5, name: "test", head_sha: "abc", workflow_id: "ci.yml", run_number: 3, status: "failure", url: RUN };
  const tasks = [task, { ...task, id: 4, run_number: 2 }, { ...task, id: 6, head_sha: "def" }, { id: 7 }];
  answer(`${api}/actions/tasks`, { workflow_runs: tasks, total_count: 4 });
  const jobs = [
    { id: 8, name: "test", status: "completed", conclusion: "failure", html_url: `${RUN}/jobs/0` },
    { id: 9, name: "docs", status: "running", conclusion: null, html_url: `${RUN}/jobs/1` },
  ];
  answer(`${api}/actions/runs/11/jobs`, { jobs, total_count: 2 });
  const { tools } = await agent("Watcher");
  expect((await tools.use("subscribe_change_request", { url })).checks).toEqual([
    { id: "status:2", name: "lint", state: "failed", url: "https://example.com/lint" },
    { id: "action-job:8", name: "test", state: "failed", url: `${RUN}/jobs/0` },
    { id: "action-job:9", name: "docs", state: "pending", url: `${RUN}/jobs/1` },
  ]);
}, 60_000);

test("a Forgejo with a port and a folder of its own can be watched", async () => {
  answer("api --login root -i /api/forgejo/v1/version", { version: "12" });
  const own = { url: "https://code.example.com:3000/git/team/app/pulls/7", api: "api --login below -i repos/team/app" };
  say({}, own);
  const { id, tools } = await agent("Watcher");
  expect(await tools.use("subscribe_change_request", { url: own.url })).toMatchObject({
    url: own.url,
    checks: [],
    checksState: "neutral",
    subscribed: true,
  });
  expect(await work(id)).toMatchObject([{ description: "code.example.com:3000/git/team/app #7" }]);
}, 60_000);

test("an agent hears why it cannot watch a pull request", async () => {
  const { id, tools } = await agent("Watcher");
  const refused = async (url: string) => {
    const result = await tools.call("subscribe_change_request", { url });
    expect(result.isError).toBe(true);
    return result.content[0]!.text;
  };
  expect(await refused("https://codeberg.org/team/app/issues/7")).toBe(
    "Enter a Gitea, Forgejo, or Codeberg pull request URL.",
  );
  expect(looks()).toEqual([]);

  const { url, api } = CLOUD;
  answer(`${api}/pulls/7`, { message: "gone" }, "404 Not Found");
  const missing = await refused(url);
  answer(`${api}/pulls/7`, { message: "who are you" }, "401 Unauthorized");
  const unknown = await refused(url);
  say({ number: 8 });
  const wrong = await refused(url);
  say({ head: { sha: "" } });
  const empty = await refused(url);
  say();
  statuses({ id: 1 });
  const strange = await refused(url);
  ctx.daemon.tea.answer({ to: `${api}/pulls/7`, text: "{}" });
  const headless = await refused(url);
  expect([missing, unknown, wrong, empty, strange, headless]).toEqual([
    'Gitea API returned HTTP 404 for repos/team/app/pulls/7: {"message":"gone"}',
    "Gitea CLI authentication failed",
    "Tea returned a pull request that does not match the watch URL.",
    "Gitea pull request #7 did not include a head commit SHA.",
    // Paseo also says where.
    expect.stringMatching(/^Could not read tea response: unexpected /),
    `Gitea CLI command failed: tea ${api}/pulls/7`,
  ]);
  expect((await ctx.client.fetchAgent(id))?.agent.waitingOn ?? 0).toBe(0);
}, 60_000);
