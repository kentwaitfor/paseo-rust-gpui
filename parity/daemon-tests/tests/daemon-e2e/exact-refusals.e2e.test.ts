// The words with which requests are refused that ask for something wrong, and what is said first if more than one thing
// is wrong. This is our own test. It compares the port with Paseo 0.22.4.
import { randomUUID } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { afterAll, beforeAll, expect, test } from "vitest";
import { WebSocket } from "ws";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

interface Answer {
  type: string;
  payload: { requestId?: string; error?: string | null; code?: string; script?: { scriptName: string } | null };
}

let context: DaemonTestContext;
let socket: WebSocket;
const heard: Answer[] = [];

beforeAll(async () => {
  context = await createDaemonTestContext();
  socket = new WebSocket(context.daemon.url);
  socket.on("message", (data, isBinary) => {
    const { message } = isBinary ? {} : JSON.parse(String(data));
    if (message) heard.push(message);
  });
  await new Promise((resolve, reject) => socket.once("open", resolve).once("error", reject));
  const client = { clientType: "browser", clientId: "refusals", protocolVersion: 1, appVersion: "0.22.4" };
  socket.send(JSON.stringify({ type: "hello", ...client, capabilities: {} }));
}, 60_000);

afterAll(async () => {
  socket?.close();
  await context?.cleanup();
});

function send(type: string, fields: object): string {
  const requestId = randomUUID();
  socket.send(JSON.stringify({ type: "session", message: { type, requestId, ...fields } }));
  return requestId;
}

const answerTo = (id: string) => heard.find((answer) => answer.payload?.requestId === id);

async function ask(type: string, fields: object): Promise<Answer["payload"]> {
  const id = send(type, fields);
  await expect.poll(() => answerTo(id), { timeout: 15_000 }).toBeDefined();
  return answerTo(id)!.payload;
}

const why = async (type: string, fields: object) => (await ask(type, fields)).error;

test("a request about an agent that is not there", async () => {
  const agent = randomUUID();
  const rewind = (agentId: string) => why("agent.rewind.request", { agentId, messageId: "x", mode: "both" });
  expect(await rewind(agent)).toBe(`Unknown agent '${agent}'`);
  expect(await rewind("x")).toBe("requireAgent: agentId must be a UUID");
  const answer = (agentId: string) => why("agent_permission_response", { agentId, response: { behavior: "allow" } });
  expect(await answer(agent)).toBe(`Request failed: Unknown agent '${agent}'`);
  expect(await answer("x")).toBe("Request failed: requireAgent: agentId must be a UUID");
}, 60_000);

test("background work of a provider that cannot stop it", async () => {
  const { client, daemon } = context;
  const { id: agentId } = await client.createAgent({ provider: "mock", model: "e2e-fast-stream", cwd: daemon.workDir });
  const stop = why("agent.background_work.stop.request", { agentId, itemId: "x", stopToken: "x" });
  expect(await stop).toBe("Background work cannot be stopped");
}, 60_000);

test("a folder that is missing counts before a provider that is", async () => {
  const cwd = context.daemon.workDir;
  const nowhere = "Working directory does not exist: /nowhere";
  const nobody = "No client registered for provider 'nobody'";
  for (const type of ["list_provider_features_request", "provider.controls.list.request"]) {
    expect(await why(type, { draftConfig: { provider: "nobody", cwd: "/nowhere" } })).toBe(nowhere);
    expect(await why(type, { draftConfig: { provider: "nobody", cwd } })).toBe(nobody);
  }
  const resume = (provider: string, overrides?: object) =>
    why("resume_agent_request", { handle: { provider, sessionId: "x" }, overrides });
  expect(await resume("nobody", { cwd: "/nowhere" })).toBe(nowhere);
  expect(await resume("nobody", { cwd })).toBe(nobody);
  expect(await resume("nobody")).toBe(nobody);
  expect(await resume("mock")).toBe('The "path" argument must be of type string. Received undefined');
}, 60_000);

test("a tunnel to a service that does not run", async () => {
  const folder = path.join(context.daemon.workDir, "project");
  await mkdir(folder);
  await writeFile(path.join(folder, "paseo.json"), JSON.stringify({ scripts: { check: { command: "true" } } }));
  const source = { kind: "directory", path: folder } as const;
  const { id } = (await context.client.createWorkspace({ source })).workspace!;
  const open = (workspaceId: string, scriptName: string) =>
    ask("workspace.script.tunnel.open.request", { workspaceId, scriptName, providerId: "nobody" });
  const close = (workspaceId: string, scriptName: string) =>
    ask("workspace.script.tunnel.close.request", { workspaceId, scriptName });
  expect(await open("x", "check")).toMatchObject({ script: null, error: "Workspace not found: x" });
  expect(await open(id, "check")).toMatchObject({ script: null, error: "Service 'check' is not running" });
  expect(await open(id, "other")).toMatchObject({ script: null, error: "Service 'other' is not running" });
  expect(await close("x", "check")).toMatchObject({ script: null, error: "Workspace not found: x" });
  expect(await close(id, "check")).toMatchObject({ script: { scriptName: "check" }, error: null });
  const error = "Script 'other' did not produce a status record";
  expect(await close(id, "other")).toMatchObject({ script: null, error });
}, 60_000);

test("requests that the protocol still has, but Paseo no longer answers", async () => {
  const forgotten = [
    send("chat/create", { name: "x" }),
    send("chat/list", {}),
    ...["chat/inspect", "chat/delete", "chat/read", "chat/wait"].map((type) => send(type, { room: "x" })),
    send("chat/post", { room: "x", body: "x" }),
    send("loop/run", { prompt: "x", cwd: context.daemon.workDir }),
    send("loop/list", {}),
    ...["loop/inspect", "loop/logs", "loop/stop"].map((type) => send(type, { id: "x" })),
  ];
  // Another request after them is answered, so they are not only slow.
  expect(await why("list_provider_features_request", { draftConfig: { provider: "x", cwd: "/nowhere" } })).toBeTruthy();
  await delay(1_000);
  expect(forgotten.map(answerTo).filter(Boolean)).toEqual([]);
}, 60_000);
