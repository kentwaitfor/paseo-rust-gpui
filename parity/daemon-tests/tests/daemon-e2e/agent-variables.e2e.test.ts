// The variables of `paseo run --env`: which program gets them, how long, and where they are kept.
// This is our own test. It compares the port with Paseo 0.22.4.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { runPaseoCli } from "../../support/cli.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const SECRET = "not-for-the-log";

let root: string;
let cwd: string;
let ctx: DaemonTestContext;

const start = () =>
  createDaemonTestContext({
    paseoHomeRoot: path.join(root, "home"),
    workDir: path.join(root, "work"),
    providerOverrides: { codex: { env: { TEST_SETTING: "settings", TEST_BOTH: "settings" } } },
  });

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "agent-variables-")));
  cwd = path.join(root, "folder");
  mkdirSync(cwd);
  ctx = await start();
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
});

/** The file in which the daemon keeps an agent. */
function saved(id: string): string {
  const folder = path.join(ctx.daemon.paseoHome, "agents");
  const files = readdirSync(folder, { recursive: true, encoding: "utf8" });
  const file = files.find((name) => path.basename(name) === `${id}.json`);
  if (!file) throw new Error(`${id} is not saved`);
  return path.join(folder, file);
}

/** The files of the daemon that have the secret. */
function whereIs(): string[] {
  const home = ctx.daemon.paseoHome;
  const files = readdirSync(home, { recursive: true, encoding: "utf8" }).map((name) => path.join(home, name));
  return files.filter((name) => {
    try {
      return statSync(name).isFile() && readFileSync(name).includes(SECRET);
    } catch {
      // A draft of another file, which is gone by now.
      return false;
    }
  });
}

async function run(...args: string[]): Promise<string> {
  const ran = await runPaseoCli({
    daemon: ctx.daemon,
    args: ["run", "--provider", "codex", "--cwd", cwd, "--detach", "--json", ...args, "respond with exactly: ready"],
  });
  expect(ran).toMatchObject({ exitCode: 0 });
  const { agentId } = JSON.parse(ran.stdout) as { agentId: string };
  await ctx.client.waitForFinish(agentId, 10_000);
  return agentId;
}

/** What the program was started with that has the agent's conversation. */
const programs = () => ctx.daemon.codex.requests("thread/start", "thread/resume").map(({ variables }) => variables);

test("the program of one agent gets its variables, also after a restart of the daemon", async () => {
  const id = await run("--env", `TEST_SECRET=${SECRET}`, "--env", "TEST_BOTH=a=b", "--env", "PASEO_WORKSPACE_ID=other");
  const chosen = { TEST_SETTING: "settings", TEST_BOTH: "a=b", TEST_SECRET: SECRET };
  expect(programs()).toEqual([chosen]);
  // What the daemon says about the agent's place counts more.
  const snapshot = (await ctx.client.fetchAgent({ agentId: id }))?.agent;
  expect(snapshot?.workspaceId).toBeTruthy();
  expect(ctx.daemon.codex.requests("thread/start")[0]?.workspaceId).toBe(snapshot?.workspaceId);

  await run();
  expect(programs()[1]).toEqual({ TEST_SETTING: "settings", TEST_BOTH: "settings" });

  await ctx.cleanup();
  ctx = await start();
  await ctx.client.sendMessage(id, "respond with exactly: again");
  await ctx.client.waitForFinish(id, 10_000);
  expect(programs().slice(2)).toEqual([chosen]);
}, 60_000);

test("the variables are kept in the agent's own file and told to nobody", async () => {
  const id = await run("--env", `TEST_SECRET=${SECRET}`);
  const file = saved(id);
  expect(JSON.parse(readFileSync(file, "utf8")).launchEnv).toEqual({ TEST_SECRET: SECRET });
  expect(JSON.stringify(await ctx.client.fetchAgent({ agentId: id }))).not.toContain(SECRET);
  expect(JSON.stringify(await ctx.client.fetchAgents())).not.toContain(SECRET);

  await expect.poll(whereIs, { timeout: 5_000 }).toEqual([file]);
}, 60_000);
