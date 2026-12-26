// This is our own test. It compares the port with Paseo 0.22.4. A client that takes nothing keeps its connection and
// misses nothing, however many messages wait, until they are more than 64 MiB. Then the daemon ends the connection at
// once, without a goodbye.
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { afterEach, beforeEach, expect, test } from "vitest";
import { WebSocket } from "ws";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";

const MIB = 1024 * 1024;
/** More than the systems keep on the way between two programs, so that the rest waits in the daemon. */
const IN_THE_WAY = 4;
const RENAMES = 5_000;

let ctx: DaemonTestContext;
let folder: string;

beforeEach(async () => {
  folder = await mkdtemp(path.join(tmpdir(), "slow-client-"));
  await writeFile(path.join(folder, "large.txt"), "x".repeat(4 * MIB));
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  await ctx.cleanup();
  await rm(folder, { recursive: true, force: true });
});

interface Heard {
  type: string;
  payload: { requestId?: string; subscriptionId?: string; agent?: { title?: string | null } };
}

/** A client that can stop to read. It takes messages only as they are, neither in chunks nor compressed. */
class SlowClient {
  readonly heard: Heard[] = [];
  closed: { code: number; reason: string } | undefined;
  readonly #socket: WebSocket;

  private constructor(socket: WebSocket) {
    this.#socket = socket;
    socket.on("message", (data) => {
      const { type, message } = JSON.parse(data.toString());
      if (type === "session") this.heard.push(message);
    });
    socket.on("close", (code, reason) => (this.closed = { code, reason: reason.toString() }));
    // The end of the connection says it too.
    socket.on("error", () => {});
  }

  static async connect(): Promise<SlowClient> {
    const socket = new WebSocket(`ws://127.0.0.1:${ctx.daemon.port}/ws`);
    const client = new SlowClient(socket);
    await new Promise((resolve) => socket.once("open", resolve));
    const hello = { type: "hello", clientId: "slow", clientType: "browser", protocolVersion: 1, appVersion: "0.22.4" };
    socket.send(JSON.stringify(hello));
    await expect.poll(() => client.heard.map(({ type }) => type), { timeout: 10_000 }).toContain("status");
    client.ask("fetch_agents_request", "agents", { subscribe: { subscriptionId: "slow" } });
    await expect.poll(() => client.answers(), { timeout: 10_000 }).toContain("agents");
    return client;
  }

  ask(type: string, requestId: string, more: object = {}): void {
    this.#socket.send(JSON.stringify({ type: "session", message: { type, requestId, ...more } }));
  }

  askForFiles(count: number): string[] {
    const ids = Array.from({ length: count }, (_, index) => `file-${index}`);
    for (const id of ids) this.ask("file_explorer_request", id, { cwd: folder, path: "large.txt", mode: "file" });
    return ids;
  }

  answers(): (string | undefined)[] {
    return this.heard.map(({ payload }) => payload.requestId);
  }

  stopReading(): void {
    this.#socket.pause();
  }

  readAgain(): void {
    this.#socket.resume();
  }

  /** Without this the daemon takes it for gone. */
  showLife(): void {
    this.#socket.send(JSON.stringify({ type: "ping" }));
  }

  leave(): void {
    this.#socket.terminate();
  }
}

test("a client that does not read for a while misses none of many messages", { timeout: 120_000 }, async () => {
  const agent = await ctx.client.createAgent({ config: { provider: "codex", cwd: folder, modeId: "full-access" } });
  const slow = await SlowClient.connect();
  try {
    slow.stopReading();
    const files = slow.askForFiles(IN_THE_WAY);
    await delay(1_000);
    const names = Array.from({ length: RENAMES }, (_, index) => `name ${index}`);
    for (let index = 0; index < RENAMES; index += 50) {
      await Promise.all(names.slice(index, index + 50).map((name) => ctx.client.updateAgent(agent.id, { name })));
      slow.showLife();
    }

    slow.readAgain();
    const titles = () =>
      slow.heard.filter(({ type }) => type === "agent_update").map(({ payload }) => payload.agent?.title);
    await expect.poll(() => new Set(titles()).size, { timeout: 30_000 }).toBeGreaterThanOrEqual(RENAMES);
    expect(new Set(titles())).toEqual(new Set([...names]));
    expect(slow.answers()).toEqual(expect.arrayContaining(files));
    expect(slow.closed).toBeUndefined();
  } finally {
    slow.leave();
  }
});

test("a client that does not read keeps its connection while less than 64 MiB wait", async () => {
  const slow = await SlowClient.connect();
  try {
    slow.stopReading();
    const files = slow.askForFiles(12);
    await delay(3_000);
    slow.readAgain();
    await expect.poll(() => slow.answers(), { timeout: 10_000 }).toEqual(expect.arrayContaining(files));
    slow.ask("ping", "after", { clientSentAt: 1 });
    await expect.poll(() => slow.answers()).toContain("after");
  } finally {
    slow.leave();
  }
});

test("the connection ends without a goodbye when more than 64 MiB wait", { timeout: 60_000 }, async () => {
  const slow = await SlowClient.connect();
  try {
    slow.stopReading();
    slow.askForFiles(24);
    await delay(3_000);
    slow.readAgain();
    await expect.poll(() => slow.closed, { timeout: 20_000 }).toEqual({ code: 1006, reason: "" });

    // Others notice nothing, and the client can come back.
    expect(await ctx.client.fetchAgents()).toMatchObject({ entries: [] });
    const again = await SlowClient.connect();
    again.leave();
  } finally {
    slow.leave();
  }
});
