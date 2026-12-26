// A message of a client can change the agent's mode. Paseo's own client does that with two requests, but others need not.
// This is our own test. It compares the port with Paseo 0.22.4.
import { randomUUID } from "node:crypto";
import { type SessionOutboundMessage, WSOutboundMessageSchema } from "@getpaseo/protocol/messages";
import { afterEach, beforeEach, expect, test } from "vitest";
import { WebSocket } from "ws";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

type Answer = Extract<SessionOutboundMessage, { type: "send_agent_message_response" }>["payload"];

let context: DaemonTestContext;
let agent: string;

beforeEach(async () => {
  context = await createDaemonTestContext();
  const { client, daemon } = context;
  agent = (await client.createAgent({ config: { provider: "codex", cwd: daemon.workDir, modeId: "auto" } })).id;
});

afterEach(() => context.cleanup());

/** Sends one message on a connection of its own. */
function send(fields: Record<string, unknown>): Promise<Answer> {
  const socket = new WebSocket(context.daemon.url.replace(/^http/, "ws"));
  const message = { type: "send_agent_message_request", requestId: randomUUID(), agentId: agent, ...fields };
  let sent = false;
  return new Promise<Answer>((resolve, reject) => {
    socket.on("error", reject);
    socket.on("open", () => {
      const hello = { type: "hello", clientType: "browser", clientId: randomUUID(), protocolVersion: 1, appVersion: "0.22.4" };
      socket.send(JSON.stringify(hello));
    });
    socket.on("message", (data) => {
      const frame = WSOutboundMessageSchema.parse(JSON.parse(data.toString()));
      if (frame.type !== "session") return;
      // Before this, the daemon does not listen for sure.
      if (frame.message.type === "status" && !sent) {
        sent = true;
        socket.send(JSON.stringify({ type: "session", message }));
      }
      if (frame.message.type === "send_agent_message_response") resolve(frame.message.payload);
      if (frame.message.type === "rpc_error") reject(new Error(JSON.stringify(frame.message.payload)));
    });
  }).finally(() => socket.close());
}

const mode = async () => (await context.client.fetchAgent({ agentId: agent }))?.agent.currentModeId;
/** Whether Codex has to ask, for each turn. */
const policies = () => context.daemon.codex.requests("turn/start").map(({ params }) => params.approvalPolicy);

test("the mode counts from the message on", async () => {
  expect(await send({ text: "Say hello", sessionMode: "full-access" })).toMatchObject({ accepted: true, error: null });
  await context.client.waitForFinish(agent, 10_000);
  expect(await mode()).toBe("full-access");
  expect(await send({ text: "Say hello again" })).toMatchObject({ accepted: true });
  await context.client.waitForFinish(agent, 10_000);
  expect(await mode()).toBe("full-access");
  expect(policies()).toEqual(["never", "never"]);
}, 30_000);

test("a mode that the agent does not have refuses the message", async () => {
  expect(await send({ text: "Say hello", sessionMode: "nope" })).toMatchObject({
    accepted: false,
    error: 'Invalid mode "nope" for codex. Valid modes are: auto, auto-review, full-access',
  });
  expect(await mode()).toBe("auto");
  expect(policies()).toEqual([]);
}, 30_000);

test("a message that waits changes the mode when it is delivered", async () => {
  await context.client.sendMessage(agent, "Run: sleep 3");
  await context.daemon.codex.arrived("turn/start");
  const waiting = await send({ text: "Say hello", sessionMode: "full-access", activeTurnBehavior: "queue", messageId: "one" });
  expect(waiting).toMatchObject({ accepted: true, deliveryStatus: "queued" });
  expect(await mode()).toBe("auto");
  // The same message with another mode is another message.
  const other = await send({ text: "Say hello", sessionMode: "auto", activeTurnBehavior: "queue", messageId: "one" });
  expect(other).toMatchObject({ accepted: false, error: "agent_request_key_conflict" });
  await expect.poll(mode, { timeout: 10_000 }).toBe("full-access");
  await context.client.waitForFinish(agent, 10_000);
  expect(policies()).toEqual(["on-request", "never"]);
}, 30_000);
