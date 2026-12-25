// The first four tests are from Paseo 0.22.4, packages/server/src/server/agent/mcp-parity.e2e.test.ts, "Suite B:
// Terminal Tools", and the fifth from mcp-server.test.ts next to it, "delivers MCP key tokens through %s after terminal
// input modes change". The setup is that of agent-tools.e2e.test.ts, and the keys go to a terminal of the daemon, where
// a script gives the program that the original started by itself. The others are not from Paseo.
import { mkdir, realpath, writeFile } from "node:fs/promises";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { type Fields, owner, Tools, url } from "../../support/agent-tools.ts";

const LONG = { timeout: 10_000, interval: 50 };

let context: DaemonTestContext;
/** The tools of an agent in `cwd`, and those of the user. */
let agent: Tools;
let user: Tools;
let cwd: string;
let workspaceId: string;

beforeAll(async () => {
  context = await createDaemonTestContext();
  const { client, daemon } = context;
  cwd = await realpath(daemon.workDir);
  workspaceId = (await client.openProject(cwd)).workspace!.id;
  await client.createAgent({ provider: "codex", cwd, workspaceId, modeId: "auto" });
  const opened = daemon.codex.requests("thread/start").at(-1)!;
  const config = opened.params.config as Record<string, { http_headers: { Authorization: string } }>;
  agent = new Tools(url(daemon), config["mcp_servers.paseo"].http_headers.Authorization.replace("Bearer ", ""));
  user = await owner(daemon);
}, 60_000);

afterAll(async () => {
  await context.cleanup();
}, 60_000);

const listed = async (tools: Tools, args: Fields = {}) => (await tools.use("list_terminals", args)).terminals as Fields[];

async function open(args: Fields = {}, tools = agent): Promise<string> {
  return (await tools.use("create_terminal", args)).id as string;
}

const lines = async (terminalId: string, more: Fields = {}) =>
  (await agent.use("capture_terminal", { terminalId, ...more })).lines as string[];

async function why(tools: Tools, name: string, args: Fields): Promise<string> {
  const refused = await tools.call(name, args);
  expect(refused.isError).toBe(true);
  return refused.content[0].text;
}

describe("Suite B: Terminal Tools", () => {
  test("create_terminal and list_terminals", async () => {
    const id = await open({ name: "Parity terminal" });
    expect(await listed(agent)).toEqual(
      expect.arrayContaining([expect.objectContaining({ id, name: "Parity terminal", cwd })]),
    );
    await agent.use("kill_terminal", { terminalId: id });
  });

  test("send_terminal_keys and capture_terminal", async () => {
    const terminalId = await open({ name: "Parity capture terminal" });
    await agent.use("send_terminal_keys", { terminalId, keys: "echo hello\r", literal: true });
    await expect.poll(() => lines(terminalId, { scrollback: true }), LONG).toEqual(
      expect.arrayContaining([expect.stringContaining("hello")]),
    );
    await agent.use("kill_terminal", { terminalId });
  });

  test("kill_terminal removes terminal", async () => {
    const terminalId = await open({ name: "Parity kill terminal" });
    expect(await agent.use("kill_terminal", { terminalId })).toEqual({ success: true });
    await expect.poll(async () => (await listed(agent)).some(({ id }) => id === terminalId), LONG).toBe(false);
  });

  test("kill_terminal with invalid id throws", async () => {
    expect(await why(agent, "kill_terminal", { terminalId: "missing-terminal-id" })).toMatch(/not found/i);
  });
});

test("delivers MCP key tokens after terminal input modes change", { timeout: 60_000 }, async () => {
  const program = path.join(cwd, "keys.cjs");
  await writeFile(
    program,
    `process.stdin.setRawMode(true);
     process.stdout.write("READY\\r\\n");
     process.stdin.on("data", (data) => {
       if (data.toString() === "application") return process.stdout.write("\\x1b[?1hAPPLICATION_READY\\r\\n");
       if (data.toString() === "normal") return process.stdout.write("\\x1b[?1lNORMAL_READY\\r\\n");
       process.stdout.write("HEX:" + data.toString("hex") + "\\r\\n");
     });`,
  );
  const terminalId = await open();
  const send = (keys: string, literal?: boolean) => agent.use("send_terminal_keys", { terminalId, keys, literal });
  const shows = (line: string) => expect.poll(() => lines(terminalId), LONG).toContain(line);
  await send(`node ${program}\r`, true);
  await shows("READY");
  await send("application", true);
  await shows("APPLICATION_READY");
  for (const [keys, hex] of [
    ["Down", "1b4f42"],
    ["Up", "1b4f41"],
    ["Left", "1b4f44"],
    ["Right", "1b4f43"],
    ["PageDown", "1b5b367e"],
    ["S-Tab", "1b5b5a"],
    ["C-r", "12"],
    ["M-b", "1b62"],
  ]) {
    await send(keys);
    await shows(`HEX:${hex}`);
  }
  await send("normal", true);
  await shows("NORMAL_READY");
  await send("Down");
  await shows("HEX:1b5b42");
  await agent.use("kill_terminal", { terminalId });
});

test("a terminal belongs to the workspace of its agent, wherever it is", async () => {
  await mkdir(path.join(cwd, "sub"), { recursive: true });
  const created = await agent.use("create_terminal", { cwd: " sub ", name: "  Below " });
  const { id } = created;
  expect(created).toEqual({ id, name: "Below", cwd: path.join(cwd, "sub") });
  const { terminals } = await context.client.listTerminals(undefined, undefined, { workspaceId });
  expect(terminals.map((terminal) => terminal.id)).toContain(id);
  expect(await listed(agent)).toEqual([created]);
  expect(await listed(agent, { cwd: "sub" })).toEqual([created]);
  expect(await listed(agent, { cwd: "elsewhere" })).toEqual([]);
  expect(await listed(agent, { all: true })).toEqual([created]);
  await agent.use("kill_terminal", { terminalId: id });
});

test("the user says where, and gets a workspace for it", async () => {
  expect(await why(user, "list_terminals", {})).toBe("cwd is required");
  expect(await why(user, "create_terminal", { cwd: "  " })).toBe("cwd is required");
  const folder = path.join(cwd, "own");
  await mkdir(folder);
  const id = await open({ cwd: folder, name: " " }, user);
  expect(await listed(user, { cwd: folder })).toEqual([{ id, name: expect.stringMatching(/^Terminal \d+$/), cwd: folder }]);
  const { entries } = await context.client.fetchWorkspaces();
  const own = entries.find((entry) => entry.workspaceDirectory === folder);
  const { terminals } = await context.client.listTerminals(undefined, undefined, { workspaceId: own!.id });
  expect(terminals.map((terminal) => terminal.id)).toEqual([id]);
  await user.use("kill_terminal", { terminalId: id });
});

test("agents read any part of a terminal", async () => {
  const terminalId = await open();
  await agent.use("send_terminal_keys", { terminalId, keys: "printf '\\033[31m%s\\n' $(seq 100)\r" });
  await expect.poll(() => lines(terminalId), LONG).toContain("100");
  const all = await agent.use("capture_terminal", { terminalId });
  expect(all).toEqual({ terminalId, lines: expect.any(Array), totalLines: (all.lines as string[]).length });
  expect(all.totalLines).toBeGreaterThan(100);
  const at = (all.lines as string[]).indexOf("7");
  expect(await lines(terminalId, { start: at, end: at + 2 })).toEqual(["7", "8", "9"]);
  expect(await lines(terminalId, { start: at, end: 2, scrollback: true })).toEqual((all.lines as string[]).slice(0, 3));
  expect(await lines(terminalId, { start: -2 })).toEqual((all.lines as string[]).slice(-2));
  expect(await lines(terminalId, { start: 5, end: 4 })).toEqual([]);
  expect(await lines(terminalId, { start: at, end: at, stripAnsi: false })).toEqual(["7"]);
  await agent.use("kill_terminal", { terminalId });
  for (const tool of ["capture_terminal", "send_terminal_keys"]) {
    expect(await why(agent, tool, { terminalId: "gone", keys: "x" })).toBe("Terminal gone not found");
  }
});

test("agents list, start and stop the scripts of a workspace", async () => {
  await writeFile(
    path.join(cwd, "paseo.json"),
    JSON.stringify({ scripts: { wait: { command: "sleep 600" }, web: { type: "service", command: "sleep 600", port: 42_211 } } }),
  );
  const list = async () => (await agent.use("list_workspace_scripts", { workspaceId })).scripts as Fields[];
  await expect.poll(async () => (await list()).map(({ scriptName }) => scriptName), LONG).toEqual(["wait", "web"]);
  const { script } = await agent.use("start_workspace_script", { workspaceId, scriptName: "wait" });
  expect(script).toMatchObject({ scriptName: "wait", type: "script", lifecycle: "running", terminalId: expect.any(String) });
  expect((await list())[0]).toEqual(script);
  const { terminalId } = script as Fields;
  expect((await listed(agent)).map(({ id }) => id)).toContain(terminalId);
  const again = { workspaceId, scriptName: "wait" };
  expect(await why(agent, "start_workspace_script", again)).toBe("Script 'wait' is already running");
  const stopped = await user.use("stop_workspace_script", again);
  expect(stopped.script).toMatchObject({ scriptName: "wait", lifecycle: "stopped", terminalId });
  expect(await why(agent, "stop_workspace_script", again)).toBe("Script 'wait' is not running");
  const unknown = { workspaceId: "nowhere", scriptName: "wait" };
  expect(await why(agent, "start_workspace_script", unknown)).toBe("Workspace not found: nowhere");
  expect(await why(agent, "list_workspace_scripts", { workspaceId: "nowhere" })).toBe("Workspace not found: nowhere");
});
