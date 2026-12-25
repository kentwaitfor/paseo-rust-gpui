// The first test is from Paseo 0.22.4, packages/server/src/server/terminal-activity-route.test.ts. Only the setup was
// changed. The others are the port's own: they check through a daemon what Paseo tests on single classes.
import { existsSync } from "node:fs";
import { mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { gzipSync } from "node:zlib";
import type { SessionOutboundMessage } from "@getpaseo/protocol/messages";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

type Attention = Extract<SessionOutboundMessage, { type: "terminal_attention_required" }>["payload"];

const WAIT = { timeout: 5_000, interval: 20 };

let daemon: TestDaemon;
let client: DaemonClient;
let cwd: string;
const others: DaemonClient[] = [];

beforeEach(async () => {
  cwd = await realpath(await mkdtemp(path.join(tmpdir(), "terminal-activity-")));
  daemon = await TestDaemon.start();
  client = await connect();
});

afterEach(async () => {
  for (const one of [client, ...others.splice(0)]) await one.close();
  await daemon.close();
  await rm(cwd, { recursive: true, force: true });
});

async function connect(): Promise<DaemonClient> {
  const one = new DaemonClient({ url: daemon.url });
  await one.connect();
  return one;
}

async function another(): Promise<DaemonClient> {
  const one = await connect();
  others.push(one);
  return one;
}

async function postTerminalActivityRaw(input: {
  port: number;
  body: Buffer;
  contentEncoding?: string;
}): Promise<number> {
  return await new Promise<number>((resolve, reject) => {
    const headers: Record<string, string | number> = {
      "content-type": "application/json",
      "content-length": input.body.byteLength,
    };
    if (input.contentEncoding) {
      headers["content-encoding"] = input.contentEncoding;
    }

    const req = http.request(
      {
        host: "127.0.0.1",
        port: input.port,
        path: "/api/terminal-activity",
        method: "POST",
        headers,
      },
      (res) => {
        res.resume();
        res.once("end", () => resolve(res.statusCode ?? 0));
      },
    );
    req.once("error", reject);
    req.end(input.body);
  });
}

test("rejects compressed request bodies on /api/terminal-activity with 415 without affecting daemon health", async () => {
  const payload = Buffer.from(
    JSON.stringify({ terminalId: "unknown", token: "bad", state: "running" }),
    "utf8",
  );
  const validGzip = gzipSync(payload);
  const trailingBytesGzip = Buffer.concat([validGzip, Buffer.from("trailing-bytes", "utf8")]);
  const malformedGzip = Buffer.from([0x1f, 0x8b, 0x08, 0x00, 0xff]);

  expect(
    await postTerminalActivityRaw({
      port: daemon.port,
      body: validGzip,
      contentEncoding: "gzip",
    }),
  ).toBe(415);

  expect(
    await postTerminalActivityRaw({
      port: daemon.port,
      body: trailingBytesGzip,
      contentEncoding: "gzip",
    }),
  ).toBe(415);

  expect(
    await postTerminalActivityRaw({
      port: daemon.port,
      body: malformedGzip,
      contentEncoding: "gzip",
    }),
  ).toBe(415);

  // Uncompressed JSON requests and health checks continue working normally.
  expect(
    await postTerminalActivityRaw({
      port: daemon.port,
      body: payload,
    }),
  ).toBe(403);

  const healthResponse = await fetch(`http://127.0.0.1:${daemon.port}/api/health`);
  expect(healthResponse.status).toBe(200);
});

/** A terminal whose program does nothing, and what an agent in it knows. */
interface Agent {
  id: string;
  workspaceId: string;
  url: string;
  token: string;
  report(state: string): Promise<number>;
}

async function openAgent(name: string, title = name): Promise<Agent> {
  const opened = await client.createWorkspace({ source: { kind: "directory", path: cwd }, title });
  const workspaceId = opened.workspace!.id;
  const file = path.join(cwd, `${name}.txt`);
  const script = `printf '%s\\n' "$PASEO_TERMINAL_ID" "$PASEO_ACTIVITY_TOKEN" "$PASEO_TERMINAL_ACTIVITY_URL" > "$0.part"; mv "$0.part" "$0"; exec sleep 600`;
  const { terminal } = await client.createTerminal(cwd, name, undefined, {
    workspaceId,
    command: "/bin/sh",
    args: ["-c", script, file],
  });
  await vi.waitFor(() => expect(existsSync(file)).toBe(true), WAIT);
  const [id, token, url] = (await readFile(file, "utf8")).split("\n");
  expect(id).toBe(terminal!.id);
  return {
    id: id!,
    workspaceId,
    url: url!,
    token: token!,
    report: (state) => post(url!, { terminalId: id, token, state }),
  };
}

async function post(url: string, body: unknown, headers: Record<string, string> = {}): Promise<number> {
  const response = await fetch(url, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
  await response.arrayBuffer();
  return response.status;
}

async function activity(agent: Agent) {
  const { terminals } = await client.listTerminals(undefined, undefined, { workspaceId: agent.workspaceId });
  const own = terminals.find((terminal) => terminal.id === agent.id)?.activity;
  return own ? { state: own.state, attentionReason: own.attentionReason ?? null } : own;
}

async function status(agent: Agent) {
  return (await client.fetchWorkspace(agent.workspaceId))?.status;
}

function hear(one: DaemonClient): Attention[] {
  const heard: Attention[] = [];
  one.subscribeRawMessages((message) => {
    if (message.type === "terminal_attention_required") heard.push(message.payload);
  });
  return heard;
}

function look(one: DaemonClient, terminal: string | null, visible = true, secondsAgo = 0): void {
  one.sendHeartbeat({
    deviceType: "web",
    focusedAgentId: null,
    focusedTerminalId: terminal,
    lastActivityAt: new Date(Date.now() - secondsAgo * 1_000).toISOString(),
    appVisible: visible,
  });
}

test("a terminal's program reports with its own token, and only plain reports count", async () => {
  const agent = await openAgent("first");
  const second = await openAgent("second");
  expect(agent.url).toBe(`http://127.0.0.1:${daemon.port}/api/terminal-activity`);
  expect(agent.token).toMatch(/^[\w-]{43}$/);
  expect(agent.token).not.toBe(second.token);
  const good = { terminalId: agent.id, token: agent.token, state: "running" };
  expect(await post(agent.url, { ...good, token: second.token })).toBe(403);
  expect(await post(agent.url, { ...good, terminalId: "unknown" })).toBe(403);
  expect(await post(agent.url, { ...good, state: "working" })).toBe(400);
  expect(await post(agent.url, { ...good, token: "" })).toBe(400);
  expect(await post(agent.url, "{")).toBe(400);
  expect(await post(agent.url, "[]")).toBe(400);
  expect(await post(agent.url, { ...good, more: "x".repeat(101 * 1024) })).toBe(413);
  expect(await post(agent.url, good, { "content-type": "text/plain" })).toBe(400);
  expect(await activity(agent)).toBe(null);
  expect(await post(agent.url, { ...good, more: 1 })).toBe(204);
  expect(await activity(agent)).toEqual({ state: "working", attentionReason: null });
  expect(await activity(second)).toBe(null);
  const read = await fetch(agent.url);
  expect(read.status).toBe(404);
  await client.killTerminal(agent.id);
  expect(await agent.report("idle")).toBe(403);
});

test("a report needs no password", async () => {
  const agent = await openAgent("agent");
  await client.setDaemonPassword({ password: "secret-password" });
  expect(await agent.report("running")).toBe(204);
  expect(await activity(agent)).toEqual({ state: "working", attentionReason: null });
  expect((await fetch(agent.url)).status).toBe(401);
});

test("a workspace shows what the agents in its terminals do", async () => {
  const agent = await openAgent("agent");
  const updates: string[] = [];
  client.subscribeRawMessages((message) => {
    if (message.type !== "workspace_update" || message.payload.kind !== "upsert") return;
    if (message.payload.workspace.id === agent.workspaceId) updates.push(message.payload.workspace.status);
  });
  await client.observeWorkspaces().ready;
  expect(await status(agent)).toBe("done");

  await agent.report("idle");
  expect(await activity(agent)).toEqual({ state: "idle", attentionReason: null });
  for (const [state, expected] of [
    ["running", "running"],
    ["needs-input", "needs_input"],
    ["running", "running"],
    ["idle", "attention"],
  ] as const) {
    await agent.report(state);
    await vi.waitFor(async () => expect(await status(agent)).toBe(expected), WAIT);
    await vi.waitFor(() => expect(updates.at(-1)).toBe(expected), WAIT);
  }
  expect(await activity(agent)).toEqual({ state: "idle", attentionReason: "finished" });
  expect(updates).toEqual(["running", "needs_input", "running", "attention"]);

  await client.killTerminal(agent.id);
  await vi.waitFor(() => expect(updates.at(-1)).toBe("done"), WAIT);
});

test("escape stops an agent that works, and a question stays", async () => {
  const agent = await openAgent("agent");
  await agent.report("running");
  client.sendTerminalInput(agent.id, { type: "input", data: "\u001b[A" });
  client.sendTerminalInput(agent.id, { type: "input", data: "x" });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(await activity(agent)).toEqual({ state: "working", attentionReason: null });
  client.sendTerminalInput(agent.id, { type: "input", data: "\u001b" });
  await vi.waitFor(async () => expect(await activity(agent)).toBe(null), WAIT);
  await agent.report("needs-input");
  client.sendTerminalInput(agent.id, { type: "input", data: "\u001b" });
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(await activity(agent)).toEqual({ state: "idle", attentionReason: "needs_input" });
});

test("reading a workspace clears what finished, and leaves questions", async () => {
  const agent = await openAgent("agent");
  const other = await openAgent("other");
  await agent.report("running");
  await agent.report("idle");
  await other.report("running");
  await other.report("idle");
  await client.clearWorkspaceAttention(agent.workspaceId);
  await vi.waitFor(
    async () => expect(await activity(agent)).toEqual({ state: "idle", attentionReason: null }),
    WAIT,
  );
  expect(await activity(other)).toEqual({ state: "idle", attentionReason: "finished" });
  await agent.report("needs-input");
  await client.clearWorkspaceAttention(agent.workspaceId);
  expect(await activity(agent)).toEqual({ state: "idle", attentionReason: "needs_input" });
});

test("looking at a terminal clears what it wants", async () => {
  const agent = await openAgent("agent");
  await agent.report("needs-input");
  look(client, agent.id, false);
  look(client, null);
  expect(await activity(agent)).toEqual({ state: "idle", attentionReason: "needs_input" });
  look(client, agent.id);
  await vi.waitFor(
    async () => expect(await activity(agent)).toEqual({ state: "idle", attentionReason: null }),
    WAIT,
  );
});

test("the client that was used last notifies the user about a terminal", async () => {
  const agent = await openAgent("agent");
  const quiet = await another();
  const last = await another();
  const heard = [client, quiet, last].map(hear);
  const event = ["terminal_attention_required" as const];
  await client.observeEvents(event, { notifications: true }).ready;
  await quiet.observeEvents(event).ready;
  await last.observeEvents(event, { notifications: true }).ready;
  look(client, null, true, 20);
  look(last, null, false, 10);
  look(quiet, null);
  await Promise.all([client, last, quiet].map((one) => one.ping()));

  await agent.report("running");
  await agent.report("needs-input");
  await vi.waitFor(() => expect(heard.map((all) => all.length)).toEqual([1, 1, 1]), WAIT);
  const { subscriptionId, serverId, ...first } = heard[2]![0]!;
  expect(subscriptionId).toEqual(expect.any(String));
  expect(serverId).toEqual(expect.any(String));
  expect(first).toEqual({
    terminalId: agent.id,
    cwd,
    workspaceId: agent.workspaceId,
    reason: "needs_input",
    title: "Terminal needs input",
    body: "agent",
    shouldNotify: true,
  });
  expect(heard.map((all) => all[0]!.shouldNotify)).toEqual([false, false, true]);

  // Nobody is notified while the user looks at it on another client.
  look(client, agent.id);
  await client.ping();
  await agent.report("running");
  await agent.report("idle");
  await vi.waitFor(() => expect(heard.map((all) => all.length)).toEqual([2, 2, 2]), WAIT);
  expect(heard[2]![1]).toMatchObject({ reason: "finished", title: "Terminal finished", shouldNotify: false });
  expect(heard.map((all) => all[1]!.shouldNotify)).toEqual([false, false, false]);
});

test("archiving a workspace ends its terminals and no others", async () => {
  const agent = await openAgent("agent");
  const other = await openAgent("other");
  const ended: string[] = [];
  client.subscribeRawMessages((message) => {
    if (message.type === "terminal_stream_exit") ended.push(message.payload.terminalId!);
  });
  await client.subscribeTerminal(agent.id);
  await client.subscribeTerminal(other.id);
  const archived = await client.archiveWorkspace(agent.workspaceId);
  expect(archived.error).toBe(null);
  expect(ended).toEqual([agent.id]);
  const { terminals } = await client.listTerminals();
  expect(terminals.map((terminal) => terminal.id)).toEqual([other.id]);
});
