// What a client reads about an agent that is archived. This is our own test. It compares the port with Paseo 0.22.4.
import { mkdtemp, realpath, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let root: string;
let context: DaemonTestContext;
let agent: string;
let workspace: string;

/** What Paseo says about every agent that has no open conversation. */
const CLOSED = {
  capabilities: {
    supportsStreaming: false,
    supportsSessionPersistence: true,
    supportsDynamicModes: false,
    supportsMcpServers: false,
    supportsReasoningStream: false,
    supportsToolInvocations: true,
    supportsRewindConversation: false,
    supportsRewindFiles: false,
    supportsRewindBoth: false,
  },
  availableModes: [],
};

const start = () => createDaemonTestContext({ paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") });

beforeEach(async () => {
  root = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-archived-agent-")));
  context = await start();
  const { client, daemon } = context;
  const made = await client.createWorkspace({ source: { kind: "directory", path: daemon.workDir } });
  workspace = made.workspace?.id as string;
  const config = { provider: "codex", cwd: daemon.workDir, modeId: "auto" };
  agent = (await client.createAgent({ config, workspaceId: workspace })).id;
  await client.sendMessage(agent, "Say hello");
  await client.waitForFinish(agent, 10_000);
  await expect.poll(read).toMatchObject({ requiresAttention: true, attentionReason: "finished" });
});

afterEach(async () => {
  await context.cleanup();
  await rm(root, { recursive: true, force: true });
});

const read = async () => (await context.client.fetchAgent({ agentId: agent }))?.agent;

test("an archived agent reads as one without a conversation", async () => {
  const open = await read();
  expect(open?.availableModes).not.toEqual([]);
  expect(open?.capabilities.supportsStreaming).toBe(true);
  await context.client.archiveAgent(agent);
  const archived = await read();
  expect(archived).toMatchObject({ ...CLOSED, status: "closed", currentModeId: "auto", requiresAttention: false });
  expect(archived?.usageScopeKey).toBeUndefined();
  expect(archived?.archivedAt).toEqual(expect.any(String));
}, 30_000);

test("nothing can wait for an archived agent or go on in its background", async () => {
  await context.client.archiveAgent(agent);
  const error = `Agent is archived: ${agent}`;
  await expect(context.client.listAgentQueue(agent)).rejects.toThrow(error);
  await expect(context.client.listAgentBackgroundWork(agent)).rejects.toThrow(error);
}, 30_000);

test("the settings of an archived agent stay", async () => {
  const { client } = context;
  await client.archiveAgent(agent);
  const before = await read();
  const error = `Agent is archived: ${agent}`;
  await expect(client.setAgentMode(agent, "full-access")).rejects.toThrow(error);
  await expect(client.setAgentModel(agent, null)).rejects.toThrow(error);
  await expect(client.setAgentThinkingOption(agent, null)).rejects.toThrow(error);
  await expect(client.applyAgentConfig(agent, {})).rejects.toThrow(error);
  expect(await read()).toEqual(before);
}, 30_000);

test("an agent that is archived with its workspace still asks for attention", async () => {
  await context.client.archiveWorkspace(workspace);
  await expect.poll(async () => (await read())?.status).toBe("closed");
  expect(await read()).toMatchObject({ ...CLOSED, requiresAttention: true, attentionReason: "finished" });
}, 30_000);

test("nobody can mark an archived agent as read", async () => {
  await context.client.archiveWorkspace(workspace);
  await expect.poll(async () => (await read())?.status).toBe("closed");
  const before = await read();
  expect(before).toMatchObject({ requiresAttention: true });
  await context.client.clearAgentAttention(agent);
  expect(await read()).toEqual(before);
}, 30_000);

test("the turn of an agent that is archived with its workspace has no end", async () => {
  const { client } = context;
  await client.sendMessage(agent, "run: sleep 600");
  const last = async () => (await client.fetchAgentTimeline(agent, { direction: "tail", limit: 0 })).entries.at(-1)?.item;
  await expect.poll(last).toMatchObject({ type: "tool_call", status: "running" });
  await client.archiveWorkspace(workspace, undefined, { force: true });
  await expect.poll(async () => (await read())?.status).toBe("closed");
  expect(await read()).toMatchObject({ requiresAttention: false, attentionReason: null });
  expect((await read())?.lastError).toBeUndefined();
  expect(await last()).toMatchObject({ type: "tool_call", status: "running" });
}, 30_000);

test("an agent that was not opened since the daemon started does not", async () => {
  await context.cleanup();
  context = await start();
  await context.client.archiveWorkspace(workspace);
  await expect.poll(async () => (await read())?.archivedAt).toEqual(expect.any(String));
  expect(await read()).toMatchObject({ ...CLOSED, requiresAttention: false, attentionReason: null });
}, 30_000);
