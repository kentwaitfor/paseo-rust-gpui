// Written for the port. Paseo 0.22.4 tests its classes for this, in packages/server/src/services/. Here a stand-in for
// `glab` says what GitLab says.
import { mkdtemp, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { owner, type Tools } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

/** Up to 20 seconds until a look, 30 more for the news to collect, and some for the way to the agent. */
const NEWS = { timeout: 60_000, interval: 100 };
const OWN = "code.example.com:8443";

let home: string;
let ctx: DaemonTestContext;

beforeEach(async () => {
  home = await mkdtemp(path.join(os.tmpdir(), "watched-merge-requests-"));
  ctx = await createDaemonTestContext({ gh: true, glab: true, paseoHomeRoot: home, workDir: path.join(home, "work") });
  ctx.daemon.glab.answer({ to: "auth status --hostname gitlab.com" });
});

afterEach(async () => {
  await ctx.cleanup();
  await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
});

/** From now on, GitLab answers a request that begins so with this. */
function answer(to: string, body: unknown, head = "200 OK", ...headers: string[]): void {
  const lines = [`HTTP/2.0 ${head}`, "Content-Type: application/json", ...headers, "", JSON.stringify(body)];
  ctx.daemon.glab.answer({ to, text: lines.join("\r\n") });
}

interface Place {
  url: string;
  api: string;
}

const CLOUD: Place = {
  url: "https://gitlab.com/team/below/app/-/merge_requests/7",
  api: "api --hostname gitlab.com -i projects/team%2Fbelow%2Fapp/merge_requests/7",
};

function say(more: object = {}, { url, api }: Place = CLOUD): void {
  answer(api, { iid: 7, state: "opened", sha: "abc", web_url: url, target_project_id: 3, ...more });
  answer(`${api}/discussions`, []);
}

const pipeline = (status: string) => ({
  head_pipeline: { id: 11, project_id: 3, status, web_url: "https://gitlab.com/team/below/app/-/pipelines/11" },
});
const JOBS = "api --hostname gitlab.com -i projects/3/pipelines/11/jobs";
const job = (more: object) => ({ id: 21, name: "build", status: "running", web_url: "https://example.com/21", ...more });

const looks = ({ api }: Place = CLOUD) => ctx.daemon.glab.calls().filter(({ args }) => args.join(" ") === api);

async function agent(title: string): Promise<{ id: string; tools: Tools }> {
  const { id } = await ctx.client.createAgent({ provider: "codex", cwd: ctx.daemon.workDir, title });
  return { id, tools: await owner(ctx.daemon, id) };
}

const work = (id: string) => ctx.client.listAgentBackgroundWork(id);
const news = () => ctx.daemon.codex.prompts().filter((prompt) => prompt.includes("change request update"));

test("an agent gets the news about a merge request that it watches", async () => {
  const { url, api } = CLOUD;
  say(pipeline("running"));
  answer(JOBS, [job({})]);
  const { id, tools } = await agent("Watcher");
  const other = await agent("Other");
  const same = "https://GitLab.com/team/below/app/merge_requests/07/diffs?x=1#top";
  const begun = await tools.use("subscribe_change_request", { url: same });
  expect(begun).toEqual({
    url,
    state: "open",
    headSha: "abc",
    checksState: "pending",
    checks: [{ id: "job:21", name: "build", state: "pending", url: "https://example.com/21" }],
    reviewDecision: null,
    subscribed: true,
    stale: false,
  });
  expect(await other.tools.use("subscribe_change_request", { url })).toEqual(begun);
  expect(looks()).toHaveLength(1);
  expect(await other.tools.use("unsubscribe_change_request", { url })).toEqual({ url, removed: true });
  expect(await work(id)).toMatchObject([{ id: `daemon:change-request-watch:${url}`, description: "team/below/app !7" }]);

  say(pipeline("failed"));
  answer(JOBS, [job({ status: "failed" }), job({ id: 22, name: "lint", status: "failed", allow_failure: true })]);
  const author = { username: "sam", name: "Sam" };
  answer(`${api}/discussions`, [
    { id: "d1", notes: [{ id: 31, body: "Why?", type: null, author }] },
    { id: "d2", notes: [{ id: 32, body: "Here", type: "DiffNote", position: {}, author }] },
    { id: "d3", notes: [{ id: 33, body: "approved this merge request", system: true, author }] },
    { id: "d4", notes: [{ id: 34, body: "changed the title", system: true, author }] },
  ]);
  answer(`${api}/approvals`, { approvals_required: 2, approvals_left: 1 });
  await expect.poll(news, NEWS).toHaveLength(1);
  const [text] = news();
  for (const line of [
    `Paseo change request update for ${url}`,
    'Check failed on abc: "build" (https://example.com/21)',
    `New comment: ${url}#note_31`,
    `${url}#note_32`,
    `Merge request approved by @sam (1/2 approvals): ${url}#note_33`,
  ]) {
    expect(text).toContain(line);
  }
  expect(text).not.toContain("lint");
  expect(text).not.toContain("#note_34");

  say({ state: "merged" });
  await expect.poll(() => work(id), NEWS).toEqual([]);
  await expect.poll(news, NEWS).toHaveLength(2);
  expect(news()[1]).toContain(`Paseo change request update for ${url}\nChange request merged.`);
}, 180_000);

test("jobs come from every page, and nobody has to be allowed to see them", async () => {
  const { url } = CLOUD;
  say(pipeline("success"));
  answer(`${JOBS}?per_page=100&page=1`, [job({ status: "success" })], "200 OK", "X-Next-Page: 2");
  answer(`${JOBS}?per_page=100&page=2`, [job({ id: 22, name: "lint", status: "success" })], "200 OK", "X-Next-Page: ");
  const { tools } = await agent("Watcher");
  const begun = await tools.use("subscribe_change_request", { url });
  expect((begun.checks as { name: string }[]).map(({ name }) => name)).toEqual(["build", "lint"]);
  expect(begun.checksState).toBe("passed");

  const hidden = { url: url.replace(/7$/, "8"), api: CLOUD.api.replace(/7$/, "8") };
  say({ ...pipeline("failed"), iid: 8 }, hidden);
  answer(JOBS, { message: "403 Forbidden" }, "403 Forbidden");
  expect(await tools.use("subscribe_change_request", { url: hidden.url })).toMatchObject({
    checks: [{ id: "pipeline:11", name: "Pipeline #11", state: "failed" }],
  });
}, 60_000);

test("a GitLab with a port and a folder of its own can be watched", async () => {
  const own = { url: `https://${OWN}/git/team/app/-/merge_requests/7`, api: "api -i projects/team%2Fapp/merge_requests/7" };
  ctx.daemon.glab.answer(
    { to: `auth status --hostname ${OWN}` },
    { to: "auth status --hostname code.example.com" },
    { to: `config get api_host --host ${OWN}`, text: OWN },
    { to: `config get subfolder --host ${OWN}`, text: "/git/" },
  );
  say({}, own);
  const { id, tools } = await agent("Watcher");
  expect(await tools.use("subscribe_change_request", { url: own.url })).toMatchObject({
    url: own.url,
    checks: [],
    subscribed: true,
  });
  expect(await work(id)).toMatchObject([{ description: `${OWN}/git/team/app !7` }]);
}, 60_000);

test("an agent hears why it cannot watch a merge request", async () => {
  const { id, tools } = await agent("Watcher");
  const refused = async (url: string) => {
    const result = await tools.call("subscribe_change_request", { url });
    expect(result.isError).toBe(true);
    return result.content[0]!.text;
  };
  expect(await refused("https://gitlab.com/team/app/-/issues/7")).toBe("Enter a GitLab merge request URL.");
  expect(ctx.daemon.glab.calls().filter(({ args }) => args[0] === "api")).toEqual([]);

  const { url } = CLOUD;
  answer(CLOUD.api, { message: "404 Not found" }, "404 Not Found");
  const missing = await refused(url);
  say({ iid: 8 });
  const wrong = await refused(url);
  say({ sha: null });
  const empty = await refused(url);
  say({ web_url: url.replace("team/below", "others") });
  const elsewhere = await refused(url);
  expect([missing, wrong, empty, elsewhere]).toEqual([
    `GitLab CLI command failed: glab ${CLOUD.api}`,
    "GitLab returned a different merge request number.",
    "GitLab merge request !7 did not include a head commit SHA.",
    "GitLab returned a merge request from a different project.",
  ]);
  expect((await ctx.client.fetchAgent(id))?.agent.waitingOn ?? 0).toBe(0);
}, 60_000);
