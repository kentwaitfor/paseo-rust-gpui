// The port's own tests of messages to phones. Paseo tests these rules on single classes. Nothing is sent to a phone:
// a stand-in takes the messages.
import { existsSync } from "node:fs";
import { mkdtemp, readFile, realpath, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import type { NotificationPreferences } from "@getpaseo/protocol/notification-preferences";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon, type TestDaemonOptions } from "../support/daemon-program.ts";
import { PushRecorder } from "../support/push-recorder.ts";

const WAIT = { timeout: 5_000, interval: 20 };
const [OPEN, HIDDEN] = ["ExponentPushToken[open]", "ExponentPushToken[hidden]"];
const TWO_DAYS_MS = 48 * 60 * 60 * 1_000;

let root: string;
let options: TestDaemonOptions;
let pushes: PushRecorder;
let daemon: TestDaemon;
let client: DaemonClient;

beforeEach(async () => {
  root = await realpath(await mkdtemp(path.join(tmpdir(), "phone-messages-")));
  pushes = await PushRecorder.start();
  options = { claude: true, env: pushes.env, paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
  await start();
});

afterEach(async () => {
  await client.close();
  await daemon.close();
  pushes.remove();
  await rm(root, { recursive: true, force: true });
});

async function start(): Promise<void> {
  daemon = await TestDaemon.start(options);
  client = new DaemonClient({ url: daemon.url });
  await client.connect();
}

const file = () => path.join(daemon.paseoHome, "push-tokens.json");

async function saved(): Promise<{ token: string; expiresAt: string; preferences?: object }[]> {
  return existsSync(file()) ? JSON.parse(await readFile(file(), "utf8")).subscriptions : [];
}

const tokens = async () => (await saved()).map(({ token }) => token);

/** An app may leave out some choices, although the client's types say that it does not. */
async function register(token: string, preferences?: object): Promise<void> {
  client.registerPushToken(token, preferences as NotificationPreferences | undefined);
  await vi.waitFor(async () => expect(await tokens()).toContain(token), WAIT);
}

/** An agent answers while nobody is at a client. */
async function finish(): Promise<string> {
  const cwd = daemon.workDir;
  const agent = await client.createAgent({ provider: "claude", model: "haiku", cwd, title: "Agent" });
  await client.sendMessage(agent.id, "Say 'hello' and nothing else");
  await vi.waitFor(async () => {
    const found = (await client.fetchAgent({ agentId: agent.id }))?.agent;
    expect(found?.requiresAttention).toBe(true);
  }, WAIT);
  return agent.id;
}

test("a phone gets the reply, or only the news if its user hides previews", async () => {
  const events = { agentFinished: true };
  await register(OPEN, { events });
  await register(HIDDEN, { events, hidePreviews: true });
  const agentId = await finish();
  const [first, second, ...more] = (await pushes.sent()).toSorted((a, b) => b.tokens[0]!.localeCompare(a.tokens[0]!));
  expect(more).toEqual([]);
  const data = { serverId: expect.any(String), agentId };
  expect(first).toEqual({
    tokens: [OPEN],
    payload: {
      title: "Agent finished",
      body: expect.stringMatching(/hello/i),
      data: { ...data, workspaceId: expect.stringMatching(/^wks_/), reason: "finished" },
    },
  });
  expect(second).toEqual({
    tokens: [HIDDEN],
    payload: { title: "Agent finished", body: "Open Paseo to view.", data },
  });
}, 60_000);

test("a phone that says nothing about its choices hears of ends", async () => {
  await register(OPEN);
  expect((await saved())[0]).not.toHaveProperty("preferences");
  await finish();
  expect((await pushes.sent()).map((push) => push.tokens)).toEqual([[OPEN]]);
}, 60_000);

test("a phone hears once about a result that nobody has read", async () => {
  await register(OPEN);
  const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir, title: "Agent" });
  await client.sendMessage(id, "Say hello");
  await vi.waitFor(async () => expect(await pushes.sent()).toHaveLength(1), WAIT);

  const status = async () => (await client.fetchAgent({ agentId: id }))?.agent.status;
  const ownTurn = async () => {
    daemon.codex.ownTurn("start");
    await vi.waitFor(async () => expect(await status()).toBe("running"), WAIT);
    daemon.codex.ownTurn("end");
    await vi.waitFor(async () => expect(await status()).toBe("idle"), WAIT);
  };
  await ownTurn();
  await client.clearAgentAttention(id);
  await ownTurn();
  // The first turn of its own would have sent its message before this one.
  await vi.waitFor(async () => expect(await pushes.sent()).toHaveLength(2), WAIT);
});

test("phones are known after a restart, until they are taken out", async () => {
  const before = Date.now();
  await register(OPEN, { events: { agentFinished: true }, plugins: { muted: ["b", " a ", "b", ""] } });
  await register(HIDDEN, { events: { agentFinished: true } });
  const [phone] = await saved();
  expect(phone!.preferences).toEqual({
    enabled: true,
    hidePreviews: false,
    events: {
      agentPermission: true,
      agentError: true,
      agentFinished: true,
      terminalNeedsInput: true,
      terminalFinished: false,
    },
    plugins: { enabled: true, muted: ["a", "b"] },
  });
  expect(phone!.expiresAt).toMatch(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
  const lease = Date.parse(phone!.expiresAt) - before;
  expect(lease).toBeGreaterThanOrEqual(TWO_DAYS_MS);
  expect(lease).toBeLessThan(TWO_DAYS_MS + 10_000);
  expect((await stat(file())).mode & 0o777).toBe(0o600);

  await client.close();
  await daemon.close();
  await start();
  await client.unregisterPushToken(HIDDEN);
  await client.unregisterPushToken("ExponentPushToken[unknown]");
  expect(await tokens()).toEqual([OPEN]);
  await finish();
  expect((await pushes.sent()).map((push) => push.tokens)).toEqual([[OPEN]]);
}, 90_000);

test("phones that were not heard of for two days get nothing, and old files are read", async () => {
  await client.close();
  await daemon.close();
  const at = (ms: number) => new Date(Date.now() + ms).toISOString();
  const subscriptions = [
    { token: "gone", expiresAt: at(-1_000) },
    { token: "there", expiresAt: at(60_000) },
    { token: "odd", expiresAt: "soon" },
  ];
  await writeFile(path.join(root, "home", ".paseo", "push-tokens.json"), JSON.stringify({ subscriptions, tokens: ["old"] }));
  await start();
  await finish();
  expect((await pushes.sent()).map((push) => push.tokens)).toEqual([["there", "old"]]);
  expect(await tokens()).toEqual(["there", "old"]);
}, 90_000);

test("a phone hears of a terminal unless its user is at a client", async () => {
  await register(OPEN);
  await register(HIDDEN, { hidePreviews: true });
  const cwd = daemon.workDir;
  const opened = await client.createWorkspace({ source: { kind: "directory", path: cwd }, title: "w" });
  const workspaceId = opened.workspace!.id;
  const note = path.join(root, "note");
  const script = `printf '%s\\n' "$PASEO_ACTIVITY_TOKEN" "$PASEO_TERMINAL_ACTIVITY_URL" > "$0.part"; mv "$0.part" "$0"; exec sleep 600`;
  const command = { workspaceId, command: "/bin/sh", args: ["-c", script, note] };
  const { terminal } = await client.createTerminal(cwd, "builder", undefined, command);
  await vi.waitFor(() => expect(existsSync(note)).toBe(true), WAIT);
  const [token, url] = (await readFile(note, "utf8")).split("\n");
  const report = async (state: string) => {
    const body = JSON.stringify({ terminalId: terminal!.id, token, state });
    const response = await fetch(url!, { method: "POST", headers: { "content-type": "application/json" }, body });
    expect(response.status).toBe(204);
  };

  await report("running");
  await report("needs-input");
  const data = { serverId: expect.any(String), terminalId: terminal!.id, workspaceId };
  const sent = (await pushes.sent()).toSorted((a, b) => b.tokens[0]!.localeCompare(a.tokens[0]!));
  const title = "Terminal needs input";
  expect(sent).toEqual([
    { tokens: [OPEN], payload: { title, body: "builder", data: { ...data, cwd } } },
    { tokens: [HIDDEN], payload: { title, body: "Open Paseo to view.", data } },
  ]);

  await client.observeEvents(["terminal_attention_required"], { notifications: true }).ready;
  client.sendHeartbeat({
    deviceType: "web",
    focusedAgentId: null,
    lastActivityAt: new Date().toISOString(),
    appVisible: true,
  });
  await report("running");
  await report("needs-input");
  expect(await pushes.sent()).toHaveLength(2);
}, 60_000);
