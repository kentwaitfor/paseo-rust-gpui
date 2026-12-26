import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { randomUUID } from "node:crypto";
import { appendFileSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { owner } from "../../support/agent-tools.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { readSavedAgent } from "../../support/saved-state.ts";

const ACP = path.join(import.meta.dirname, "..", "..", "stand-ins", "acp-with-modes.cjs");

let ctx: DaemonTestContext;

beforeEach(async () => {
  const own = { extends: "acp", label: "Own", command: [process.execPath, ACP] };
  ctx = await createDaemonTestContext({ claude: true, providerOverrides: { own } });
});

afterEach(() => ctx?.cleanup());

const create = async (provider: string) =>
  (await ctx.client.createAgent({ provider, cwd: ctx.daemon.workDir, title: "Mine" })).id;

async function say(id: string, text: string): Promise<void> {
  await ctx.client.sendMessage(id, text);
  expect((await ctx.client.waitForFinish(id, 20_000)).status).toBe("idle");
}

const saved = (id: string) => readSavedAgent(ctx.daemon.paseoHome, id)?.persistence;

describe("what an ACP agent needs to be opened again", () => {
  test("stays as it was at the opening, except for the agent's own title", async () => {
    const id = await create("own");
    const opened = { provider: "acp", cwd: ctx.daemon.workDir, model: "m1" };
    await say(id, "hello");
    await vi.waitFor(() => expect(saved(id)?.metadata).toEqual({ ...opened, title: "Mine" }));

    await ctx.client.setAgentModel(id, "m2");
    await say(id, "change");
    await vi.waitFor(() => expect(saved(id)?.metadata).toEqual({ ...opened, title: "The agent's title" }));
    const { agent } = (await ctx.client.fetchAgent({ agentId: id }))!;
    expect(agent).toMatchObject({ currentModeId: "code", title: "Mine" });

    await ctx.client.refreshAgent(id);
    const reopened = { ...opened, model: "m2", modeId: "code", title: "Mine" };
    await vi.waitFor(() => expect(saved(id)?.metadata).toEqual(reopened));
  });
});

describe("what was said outside Paseo", () => {
  test("comes with a refresh: an unfinished tool call ends, and the user's last message here stays the last", async () => {
    const id = await create("claude");
    await say(id, "hello");
    await vi.waitFor(() => expect(saved(id)?.sessionId).toBeTruthy());
    const projects = path.join(ctx.daemon.userHome, ".claude", "projects");
    const files = readdirSync(projects, { recursive: true, encoding: "utf8" });
    const file = path.join(projects, files.find((name) => name.endsWith(`${saved(id)!.sessionId}.jsonl`))!);
    const lines = readFileSync(file, "utf8").trim().split("\n");
    const last = lines.map((line) => JSON.parse(line)).findLast((line) => line.type === "assistant");
    const call = { type: "tool_use", id: "toolu_outside", name: "Bash", input: { command: "sleep 100" } };
    const message = { ...last.message, id: `msg_${randomUUID()}`, content: [call], stop_reason: "tool_use" };
    const timestamp = new Date().toISOString();
    const asked = { ...last, type: "user", uuid: randomUUID(), parentUuid: last.uuid, timestamp };
    asked.message = { role: "user", content: "from outside" };
    const called = { ...last, uuid: randomUUID(), parentUuid: asked.uuid, timestamp, message };
    appendFileSync(file, `${JSON.stringify(asked)}\n${JSON.stringify(called)}\n`);

    const status = async () => {
      const timeline = await ctx.client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
      return timeline.entries.flatMap(({ item }) => (item.type === "tool_call" ? [item.status] : []));
    };
    const lastMessage = async () => (await ctx.client.fetchAgent({ agentId: id }))!.agent.lastUserMessageAt;
    const before = await lastMessage();
    expect(before).toBeTruthy();
    await ctx.client.refreshAgent(id);
    await vi.waitFor(async () => expect(await status()).toEqual(["running"]));
    expect(await lastMessage()).toBe(before);
    await ctx.client.refreshAgent(id);
    await vi.waitFor(async () => expect(await status()).toEqual(["canceled"]));
  });
});

describe("an answer to a request that nobody made", () => {
  test.each([
    ["codex", "No pending Codex app-server permission request with id 'nope'"],
    ["claude", "No pending permission request with id 'nope'"],
    ["own", "No pending permission request with id 'nope'"],
  ])("is refused in the words of %s", async (provider, words) => {
    const id = await create(provider);
    await say(id, "hello");
    const tools = await owner(ctx.daemon);
    const answer = { agentId: id, requestId: "nope", response: { behavior: "allow" } };
    const result = await tools.call("respond_to_permission", answer);
    expect(result.content[0]!.text).toContain(words);
  });
});

describe("the list of providers", () => {
  test("is sent to clients as soon as it loads", async () => {
    const capabilities = {
      [CLIENT_CAPS.ownedSubscriptions]: false,
      [CLIENT_CAPS.explicitEventSubscriptions]: false,
      [CLIENT_CAPS.compactProviderSnapshots]: false,
      [CLIENT_CAPS.providerSnapshotReferences]: false,
    };
    const client = new DaemonClient({ url: ctx.daemon.url, providerSnapshots: "wire", capabilities });
    try {
      await client.connect();
      const heard: string[][] = [];
      client.on("providers_snapshot_update", ({ payload }) => {
        const enabled = payload.entries.filter((entry) => ["own", "mock"].includes(entry.provider));
        heard.push(enabled.map((entry) => entry.status));
      });
      await client.getProvidersSnapshot();
      await vi.waitFor(() => expect(heard.at(-1)).toEqual(["ready", "ready"]), 10_000);
      expect(heard[0]).toEqual(["loading", "loading"]);
    } finally {
      await client.close();
    }
  });
});

test("the answer that the daemon is well has the time as text", async () => {
  const answer = await fetch(`http://127.0.0.1:${ctx.daemon.port}/api/health`);
  const { status, timestamp } = (await answer.json()) as Record<string, string>;
  expect(status).toBe("ok");
  expect(timestamp).toMatch(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
  expect(Math.abs(Date.parse(timestamp!) - Date.now())).toBeLessThan(60_000);
});
