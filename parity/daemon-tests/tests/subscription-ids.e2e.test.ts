// Not one of Paseo's tests. It records how Paseo 0.22.4 treats subscription ids that a client names.
import { writeFileSync } from "node:fs";
import path from "node:path";

import { afterEach, beforeEach, expect, test } from "vitest";
import { WebSocket } from "ws";

import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";

type Message = { type: string; payload: Record<string, unknown> };

const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const REFUSAL = "Subscription IDs are assigned by the host";

let ctx: DaemonTestContext;
let sockets: WebSocket[];

beforeEach(async () => {
  sockets = [];
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  for (const socket of sockets) socket.close();
  await ctx.cleanup();
});

/** Connects as a client of its own, and returns how to ask something. */
async function connect(capabilities: Record<string, boolean>) {
  const socket = new WebSocket(`ws://127.0.0.1:${ctx.daemon.port}/ws`);
  sockets.push(socket);
  const waiting = new Map<string, (message: Message) => void>();
  const welcomed = new Promise<void>((resolve, reject) => {
    socket.once("error", reject);
    socket.on("message", (data, isBinary) => {
      if (isBinary) return;
      const frame = JSON.parse(data.toString());
      if (frame.type !== "session") return;
      const message: Message = frame.message;
      if (message.type === "status" && message.payload.status === "server_info") resolve();
      waiting.get(message.payload.requestId as string)?.(message);
    });
  });
  await new Promise((resolve) => socket.once("open", resolve));
  socket.send(
    JSON.stringify({
      type: "hello",
      clientType: "browser",
      clientId: `subscription-ids-${sockets.length}`,
      protocolVersion: 1,
      appVersion: "0.22.4",
      capabilities,
    }),
  );
  await welcomed;
  let asked = 0;
  return async (request: Record<string, unknown>) => {
    const requestId = `ask-${asked++}`;
    const answer = new Promise<Message>((resolve) => waiting.set(requestId, resolve));
    socket.send(JSON.stringify({ type: "session", message: { ...request, requestId } }));
    return await answer;
  };
}

/** Every request that can name its subscription. */
async function requests(subscriptionId?: string) {
  const cwd = ctx.daemon.workDir;
  writeFileSync(path.join(cwd, "a.txt"), "text");
  const agent = await ctx.client.createAgent({ provider: "codex", cwd, modeId: "auto" });
  const subscribe = { subscriptionId };
  return {
    lists: [
      { type: "fetch_agents_request", subscribe },
      { type: "fetch_agents_request", scope: "active", sync: {}, subscribe },
      { type: "fetch_workspaces_request", subscribe },
      { type: "fetch_workspaces_request", sync: {}, subscribe },
      { type: "fs.file.subscribe.request", cwd, path: "a.txt", subscriptionId },
    ],
    queue: { type: "agent.queue.sync.request", args: { agentId: agent.id }, subscribe },
  };
}

test.each(["mine", " ", ""])("a modern client may not name a subscription %j", async (id) => {
  const ask = await connect({ owned_subscriptions: true });
  const { lists, queue } = await requests(id);
  for (const request of lists) {
    const answer = await ask(request);
    expect(answer.type).toBe("rpc_error");
    expect(answer.payload).toMatchObject({
      requestType: request.type,
      error: `Request failed: ${REFUSAL}`,
      code: "handler_error",
    });
  }
  expect((await ask(queue)).payload).toEqual({ requestId: expect.any(String), error: REFUSAL });
  const unknown = await ask({ ...queue, args: { agentId: "nope" } });
  expect(unknown.payload.error).toBe("Unknown agent 'nope'");
});

test("the name is refused before anything else that is wrong with a list", async () => {
  const ask = await connect({ owned_subscriptions: true });
  const page = { limit: 5, cursor: "nope" };
  const named = await ask({ type: "fetch_agents_request", page, subscribe: { subscriptionId: "a" } });
  expect(named.payload.code).toBe("handler_error");
  const unnamed = await ask({ type: "fetch_agents_request", page, subscribe: {} });
  expect(unnamed.payload.code).toBe("invalid_cursor");
});

test("a modern client gets an id that the daemon made", async () => {
  const ask = await connect({ owned_subscriptions: true });
  const { lists, queue } = await requests();
  for (const request of [...lists, queue]) {
    expect((await ask(request)).payload.subscriptionId).toMatch(UUID);
  }
});

test.each([
  [" mine ", /^mine$/],
  [" ", UUID],
  ["", UUID],
])("an old client may name a subscription %j", async (id, want) => {
  const ask = await connect({});
  const { lists, queue } = await requests(id);
  for (const request of [...lists, queue]) {
    expect((await ask(request)).payload.subscriptionId).toMatch(want);
  }
});
