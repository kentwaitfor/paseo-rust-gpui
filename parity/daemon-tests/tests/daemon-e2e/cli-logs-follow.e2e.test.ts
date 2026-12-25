// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/cli-logs-follow.e2e.test.ts. The command line program is the
// published one. What Paseo adds inside the running daemon is saved before it starts, or comes from a turn of the
// stand-in for Codex, so what arrives live there also has a user's message, and the reply comes in parts.
import type { AgentTimelineItem } from "@getpaseo/protocol/agent-types";
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { afterEach, expect, test } from "vitest";
import { WebSocket, WebSocketServer } from "ws";
import { refuseRealOnes } from "../../../src/programs.ts";
import { PASEO, runPaseoCli, withoutPaseo } from "../../support/cli.ts";
import type { TestDaemon } from "../../support/daemon-program.ts";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";
import { createContextWithTimelines } from "../../support/saved-timeline.ts";

const cleanups: (() => Promise<void>)[] = [];

afterEach(async () => {
  while (cleanups.length > 0) await cleanups.pop()!();
}, 60_000);

async function start(...timelines: AgentTimelineItem[][]) {
  const ctx = await createContextWithTimelines(timelines);
  cleanups.push(ctx.cleanup);
  return ctx;
}

/** A program that goes on until it is stopped. */
class Follower {
  readonly program: ChildProcess;
  readonly closed: Promise<unknown[]>;
  stdout = "";
  stderr = "";

  constructor(daemon: Pick<TestDaemon, "port" | "paseoHome">, args: string[], isRead = true) {
    const env = { ...withoutPaseo(process.env), PASEO_HOME: daemon.paseoHome };
    refuseRealOnes(env);
    const all = [...PASEO, "--host", `127.0.0.1:${daemon.port}`, ...args];
    this.program = spawn(process.execPath, all, { env, stdio: ["ignore", "pipe", "pipe"] });
    this.closed = once(this.program, "close");
    if (isRead) this.program.stdout!.on("data", (chunk: Buffer) => (this.stdout += chunk.toString()));
    else this.program.stdout!.destroy();
    this.program.stderr!.on("data", (chunk: Buffer) => (this.stderr += chunk.toString()));
    cleanups.push(async () => {
      this.program.kill("SIGKILL");
      await this.closed;
    });
  }

  async follows(): Promise<void> {
    const said = () => {
      if (this.program.exitCode !== null) throw new Error(`CLI exited before following logs: ${this.stderr}`);
      return this.stdout + this.stderr;
    };
    await expect.poll(said, { timeout: 20_000 }).toContain("Following logs");
  }

  async stop(): Promise<unknown[]> {
    this.program.kill("SIGINT");
    return this.closed;
  }
}

async function expectFollowTranscript(
  daemon: TestDaemon,
  agentId: string,
  { filter, emit }: { filter: string; emit: () => Promise<string> },
) {
  const args = ["logs", agentId, "--follow", "--tail", "0", "--no-color", "--filter", filter];
  const follow = new Follower(daemon, args);
  await follow.follows();
  const expected = await emit();
  await expect.poll(() => follow.stdout, { timeout: 10_000 }).toContain(expected + "\n");
  await follow.stop();
  const separator = "---\n";
  expect(follow.stdout, follow.stderr).toContain(separator);
  const transcript = follow.stdout.slice(follow.stdout.indexOf(separator) + separator.length);
  expect(transcript.trim(), follow.stderr).toBe(expected);
}

test("logs shows error notifications in text and preserves every level in JSON", async () => {
  const history: AgentTimelineItem[] = [
    { type: "notification", level: "error", message: "Policy rejected.\nRemove the blocked token." },
    { type: "notification", level: "warning", message: "Retry required." },
    { type: "notification", level: "info", message: "Ready to retry." },
  ];
  const reply: AgentTimelineItem = { type: "assistant_message", text: "Ready for another prompt." };
  const { daemon, client, agentIds } = await start(history, [...history, reply]);
  const [id, answered] = agentIds as [string, string];
  const read = async (...args: string[]) => (await runPaseoCli({ daemon, args })).stdout;

  expect(await read("logs", id, "--tail", "100", "--no-color")).toBe(
    "[Error] Policy rejected.\nRemove the blocked token.\n",
  );
  expect(JSON.parse(await read("logs", id, "--json"))).toEqual({ agentId: id, items: history });
  expect(await read("logs", id, "--tail", "1")).toBe("No activity to display.\n");
  expect(JSON.parse(await read("wait", answered, "--json", "--timeout", "2"))).toMatchObject({
    status: "idle",
    message: "Agent is idle.\nLast 5 activity items:\nReady for another prompt.",
  });

  await expectFollowTranscript(daemon, id, {
    filter: "notification",
    emit: async () => {
      await client.sendMessage(id, "HOOK blocked | feedback: Live rejection. | stop: Try again.");
      return "[Error] Live rejection.\n\nTry again.";
    },
  });
}, 60_000);

test("logs --follow preserves the same assistant text as one-shot logs", async () => {
  const ctx = await createDaemonTestContext();
  cleanups.push(ctx.cleanup);
  const { client, daemon } = ctx;
  const config = { provider: "codex", cwd: daemon.workDir, title: "Follow transcript regression" };
  const agent = await client.createAgent({ ...config, modeId: "full-access" });
  await expectFollowTranscript(daemon, agent.id, {
    filter: "assistant_message",
    emit: async () => {
      await client.sendMessage(agent.id, "respond with exactly: paseo-pr-cycle 한국어 보고서");
      expect((await client.waitForFinish(agent.id, 20_000)).status).toBe("idle");
      const transcript = await client.fetchAgentTimeline(agent.id, {
        direction: "tail",
        limit: 100,
        projection: "projected",
      });
      const texts = transcript.entries.map(({ item }) => (item.type === "assistant_message" ? item.text : ""));
      expect(texts.join("")).not.toBe("");
      return texts.join("").trim();
    },
  });
}, 60_000);

test("omitted after limit pages forward while explicit zero preserves complete CLI history", async () => {
  const items = Array.from({ length: 451 }, (_, index) => ({ type: "user_message" as const, text: String(index) }));
  const { client, agentIds } = await start(items);
  const id = agentIds[0]!;
  const allTail = await client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
  expect(allTail.entries).toHaveLength(451);
  const cursor = { epoch: allTail.epoch, seq: allTail.window.maxSeq - 451 };

  const first = await client.fetchAgentTimeline(id, { direction: "after", cursor });
  expect(first.entries).toHaveLength(200);
  expect(first.hasNewer).toBe(true);
  expect(first.endCursor).toEqual({ epoch: cursor.epoch, seq: cursor.seq + 200 });
  const second = await client.fetchAgentTimeline(id, { direction: "after", cursor: first.endCursor! });
  const third = await client.fetchAgentTimeline(id, { direction: "after", cursor: second.endCursor! });
  expect(second.entries).toHaveLength(200);
  expect(third.entries).toHaveLength(51);
  expect(third.hasNewer).toBe(false);
  expect([...first.entries, ...second.entries, ...third.entries].map((entry) => entry.item)).toEqual(items);
  const allAfter = await client.fetchAgentTimeline(id, { direction: "after", cursor, limit: 0 });
  expect(allAfter.entries).toHaveLength(451);
  expect(allAfter.hasNewer).toBe(false);
}, 60_000);

test.each([
  { label: "--json", flags: ["--json"] },
  { label: "--format json", flags: ["--format", "json"] },
])(
  "logs --follow $label keeps history, live items and notices on their channels",
  async ({ flags }) => {
    const history: AgentTimelineItem[] = [
      { type: "user_message", text: "Saved JSON prompt" },
      { type: "assistant_message", text: "Saved JSON reply", messageId: "saved" },
    ];
    const { daemon, client, agentIds } = await start(history);
    const id = agentIds[0]!;
    const follow = new Follower(daemon, ["logs", id, "--follow", ...flags]);
    await follow.follows();
    const items = () =>
      follow.stdout
        .split("\n")
        .slice(0, -1)
        .map((line) => JSON.parse(line) as AgentTimelineItem);
    const reply = () =>
      items()
        .slice(history.length)
        .map((item) => (item.type === "assistant_message" ? item.text : ""))
        .join("");
    await client.sendMessage(id, "respond with exactly: Live JSON reply");
    await expect.poll(reply, { timeout: 10_000 }).toBe("Live JSON reply");
    await follow.stop();

    expect(items().slice(0, history.length)).toEqual(history);
    const live = items().slice(history.length);
    expect(live[0]).toMatchObject({ type: "user_message", text: "respond with exactly: Live JSON reply" });
    expect(new Set(live.slice(1).map((item) => item.type))).toEqual(new Set(["assistant_message"]));
    expect(follow.stderr).toContain("Following logs");
    expect(follow.stdout).not.toContain("Following logs");
  },
  60_000,
);

test.each([
  { label: "--json", command: ["logs"], flags: ["--json"] },
  { label: "--format json", command: ["agent", "logs"], flags: ["--format", "json"] },
])(
  "logs --follow $label exits when stdout closes before saved history is written",
  async ({ command, flags }) => {
    // No turn is started: the saved history must trigger shutdown on its own.
    const saved = "Saved reply before the reader closes";
    const { daemon, agentIds } = await start([{ type: "assistant_message", text: saved, messageId: "saved" }]);
    const follow = new Follower(daemon, [...command, agentIds[0]!, "--follow", ...flags], false);
    await expect.poll(() => follow.program.exitCode, { timeout: 10_000 }).toBe(0);
    expect(await follow.closed, follow.stderr).toEqual([0, null]);
  },
  30_000,
);

test("logs --follow stops on SIGINT while subscription startup is waiting", async () => {
  const ctx = await createDaemonTestContext();
  cleanups.push(ctx.cleanup);
  const { client, daemon } = ctx;
  const agent = await client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "full-access" });

  const proxy = new WebSocketServer({ port: 0, host: "127.0.0.1" });
  await once(proxy, "listening");
  const upstreams: WebSocket[] = [];
  cleanups.push(async () => {
    for (const socket of [...upstreams, ...proxy.clients]) socket.terminate();
    await new Promise<void>((done) => proxy.close(() => done()));
  });
  let waitingForSubscription = false;
  proxy.on("connection", (downstream) => {
    const upstream = new WebSocket(`ws://127.0.0.1:${daemon.port}/ws`);
    upstreams.push(upstream);
    const connected = once(upstream, "open");
    downstream.on("message", async (data, binary) => {
      await connected;
      const frame = binary ? undefined : JSON.parse(data.toString());
      // Hold only the subscription request. All other traffic uses the real daemon.
      if (frame?.message?.type === "agent.timeline.set_subscription.request") {
        waitingForSubscription = true;
        return;
      }
      upstream.send(data, { binary });
    });
    upstream.on("message", (data, binary) => downstream.send(data, { binary }));
    downstream.on("close", () => upstream.close());
  });

  const { port } = proxy.address() as { port: number };
  const follow = new Follower({ port, paseoHome: daemon.paseoHome }, ["logs", agent.id, "--follow", "--json"]);
  await expect.poll(() => waitingForSubscription, { timeout: 10_000 }).toBe(true);
  follow.program.kill("SIGINT");
  await expect.poll(() => follow.program.exitCode, { timeout: 5_000 }).toBe(0);
  expect(await follow.closed).toEqual([0, null]);
}, 30_000);
