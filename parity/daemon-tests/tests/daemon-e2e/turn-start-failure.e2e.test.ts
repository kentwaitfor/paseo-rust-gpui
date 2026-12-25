import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { chmodSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { CodexStandIn } from "../../support/codex-stand-in.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const ECHO = path.join(import.meta.dirname, "..", "..", "stand-ins", "acp-echo-fixture.cjs");
const FAILED = ["timeline:user_message", "timeline:assistant_message", "turn_failed", "attention_required"];

let ctx: DaemonTestContext;
let folder: string;
let client: DaemonClient;
/** What the client heard of conversations, in order. */
let heard: string[];
let statuses: string[];

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(tmpdir(), "turn-start-failure-")));
  // While this file is there, the program cannot start.
  const start = path.join(folder, "start.sh");
  writeFileSync(start, `#!/bin/sh\n[ -e "${folder}/broken" ] && exit 3\nexec "$@"\n`);
  chmodSync(start, 0o755);
  const command = [start, process.execPath, ECHO, path.join(folder, "pids")];
  ctx = await createDaemonTestContext({
    providerOverrides: {
      echo: { extends: "acp", label: "Echo", command },
      forgetful: { extends: "acp", label: "Forgetful", command: [...command, "no-load"] },
    },
  });
  // An older client hears of all conversations from their beginning.
  const capabilities = { [CLIENT_CAPS.selectiveAgentTimeline]: false, [CLIENT_CAPS.ownedSubscriptions]: false };
  client = new DaemonClient({ url: ctx.daemon.url, capabilities });
  await client.connect();
  await client.fetchAgents({ subscribe: {} });
  heard = [];
  statuses = [];
  client.on("agent_stream", ({ payload: { event } }) => {
    heard.push(event.type === "timeline" ? `timeline:${event.item.type}` : event.type);
  });
  client.on("agent_update", ({ payload }) => {
    if (payload.kind === "upsert" && statuses.at(-1) !== payload.agent.status) statuses.push(payload.agent.status);
  });
});

afterEach(async () => {
  await client?.close();
  await ctx?.cleanup();
  await rm(folder, { recursive: true, force: true });
});

const create = async (provider: string) =>
  (await client.createAgent({ provider, cwd: ctx.daemon.workDir, title: "Starts" })).id;

/** What became of a message, and what was heard meanwhile. */
async function say(id: string, text: string) {
  heard = [];
  statuses = [];
  const refused = await client.sendMessage(id, text).then(
    () => null,
    (error: Error) => error.message,
  );
  const { status } = await client.waitForFinish(id, 15_000);
  const last = status === "error" ? "turn_failed" : "turn_completed";
  if (refused === null || status === "error") await vi.waitFor(() => expect(heard).toContain(last));
  await delay(200);
  return { refused, status, heard };
}

async function kill(pid: number): Promise<void> {
  process.kill(pid, "SIGKILL");
  await vi.waitFor(() => expect(() => process.kill(pid, 0)).toThrow(), { timeout: 5_000 });
  // The daemon has to notice it, too.
  await delay(500);
}

const echoPid = () => Number(readFileSync(path.join(folder, "pids"), "utf8").trim().split("\n").at(-1));

describe("a turn that cannot start", { timeout: 60_000 }, () => {
  test("is never announced, only its failure", async () => {
    const codex = new CodexStandIn(ctx.daemon.userHome);
    const id = await create("codex");
    expect(await say(id, "one")).toMatchObject({ refused: null, status: "idle" });
    codex.failAlways("turn/start", "No turn");
    const failed = { refused: "No turn", status: "error", heard: FAILED };
    expect(await say(id, "two")).toEqual(failed);
    expect(statuses).not.toContain("running");
    codex.stopFailing("turn/start");
    expect(await say(id, "three")).toMatchObject({ refused: null, status: "idle" });
    expect(heard).toContain("turn_started");
  });

  test("leaves the message in the conversation when Codex does not start again", async () => {
    const codex = new CodexStandIn(ctx.daemon.userHome);
    const id = await create("codex");
    await say(id, "one");
    codex.failAlways("initialize", "Broken");
    await kill(codex.requests("turn/start").at(-1)!.pid);
    const failed = { refused: "Broken", status: "error", heard: FAILED };
    expect(await say(id, "two")).toEqual(failed);
    // The user was called already.
    expect(await say(id, "three")).toEqual({ ...failed, heard: FAILED.slice(0, 3) });
    codex.stopFailing("initialize");
    expect(await say(id, "four")).toMatchObject({ refused: null, status: "idle" });
    expect(statuses).toEqual(["running", "idle"]);

    const { entries } = await client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
    const texts = entries.map(({ item }) => ("text" in item ? item.text : item.type));
    const error = "[System Error] Broken";
    expect(texts).toEqual(["one", "Hello world", "two", error, "three", error, "four", "Hello world"]);
  });

  test("closes the agent when its ACP program does not start again", async () => {
    const id = await create("echo");
    await say(id, "one");
    writeFileSync(path.join(folder, "broken"), "");
    await kill(echoPid());
    const { refused, heard: silence } = await say(id, "two");
    expect([typeof refused, silence]).toEqual(["string", []]);
    const { agent } = (await client.fetchAgent(id))!;
    expect(agent).toMatchObject({ status: "closed", availableModes: [], capabilities: { supportsStreaming: false } });

    rmSync(path.join(folder, "broken"));
    expect(await say(id, "three")).toEqual({
      refused: null,
      status: "idle",
      heard: [
        "thread_started",
        "timeline:user_message",
        "turn_started",
        "thread_started",
        "timeline:assistant_message",
        "turn_completed",
        "attention_required",
      ],
    });
  });

  test("fails for an ACP program that cannot open a conversation again", async () => {
    heard = [];
    const id = await create("forgetful");
    expect(heard).toEqual(["thread_started"]);
    await say(id, "one");
    await kill(echoPid());
    const refused = "ACP agent disconnected (signal SIGKILL)";
    expect(await say(id, "two")).toEqual({ refused, status: "error", heard: FAILED });
  });
});
