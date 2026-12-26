// This is our own test. All conversations with Claude share one process with Anthropic's SDK, as they share Paseo's
// daemon there. What goes wrong in one of them must stay there. The real `claude` runs, with a scripted model.
import { execFileSync } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import type { ServerResponse } from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { expect, onTestFinished, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";
import { OwnModel, send } from "../../support/own-model.ts";

const ours = test.skipIf(!process.env.PARITY_DAEMON);
const LIMIT = 120_000;

function answer(response: ServerResponse, text: string): void {
  const usage = { input_tokens: 1, output_tokens: 1 };
  const message = { id: "msg_1", type: "message", role: "assistant", model: "claude", content: [], usage };
  send(response, [
    { type: "message_start", message },
    { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
    { type: "content_block_delta", index: 0, delta: { type: "text_delta", text } },
    { type: "content_block_stop", index: 0 },
    { type: "message_delta", delta: { stop_reason: "end_turn", stop_sequence: null }, usage },
    { type: "message_stop" },
  ]);
}

/** Says its name, and only after `release` if somebody asked it to wait. */
async function startModel(name: string) {
  const { promise: released, resolve: release } = Promise.withResolvers<void>();
  const model = await OwnModel.start("/v1/messages", async (response, index) => {
    if (model.requests[index]!.includes("please wait")) await released;
    answer(response, `${name} is here.`);
  });
  onTestFinished(() => model.stop());
  return { model, release };
}

async function start() {
  const first = await startModel("First");
  const second = await startModel("Second");
  const ctx = await createDaemonTestContext({
    claude: true,
    env: { ANTHROPIC_BASE_URL: first.model.url },
    providerOverrides: {
      other: { extends: "claude", label: "Other", env: { ANTHROPIC_BASE_URL: second.model.url } },
    },
  });
  onTestFinished(() => ctx.cleanup(), 60_000);
  const { client, daemon } = ctx;

  /** The processes that the daemon started, directly or not, with their command lines. */
  const processes = () => {
    const lines = execFileSync("ps", ["-axww", "-o", "pid=,ppid=,command="], { encoding: "utf8" }).trim().split("\n");
    const all = lines.map((line) => {
      const [, pid, parent, command] = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line)!;
      return { pid: Number(pid), parent: Number(parent), command: command! };
    });
    const found = all.filter(({ pid }) => pid === daemon.pid);
    for (const { pid } of found) found.push(...all.filter(({ parent }) => parent === pid));
    return found;
  };
  const helpers = () => processes().filter(({ command }) => command.includes("claude-helper/helper.mjs"));
  const claudes = () => processes().filter(({ parent }) => helpers().some(({ pid }) => pid === parent));

  /** An agent in a folder of its own, and the process of its `claude`. */
  const open = async (provider: string) => {
    const cwd = await mkdtemp(path.join(tmpdir(), "shared-helper-"));
    onTestFinished(() => rm(cwd, { recursive: true, force: true }));
    const { id } = await client.createAgent({ provider, cwd });
    const before = claudes().map(({ pid }) => pid);
    await client.sendMessage(id, "Hello");
    expect((await client.waitForFinish(id, 30_000)).status).toBe("idle");
    const claude = claudes().find(({ pid }) => !before.includes(pid))!.pid;
    return { id, claude };
  };
  const status = async (id: string) => (await client.fetchAgent(id))!.agent;
  const said = async (id: string) => {
    const { entries } = await client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
    return entries.flatMap(({ item }) => (item.type === "assistant_message" ? [item.text] : []));
  };
  return { client, first, second, helpers, claudes, open, status, said };
}

ours("conversations share one process and keep their own settings", { timeout: LIMIT }, async () => {
  const { open, helpers, claudes, said } = await start();
  const one = await open("claude");
  const other = await open("other");
  const more = await open("claude");
  expect(helpers()).toHaveLength(1);
  expect(claudes()).toHaveLength(3);
  expect(await said(one.id)).toEqual(["First is here."]);
  expect(await said(other.id)).toEqual(["Second is here."]);
  expect(await said(more.id)).toEqual(["First is here."]);
});

ours("one conversation fails, is stopped or is archived while another works", { timeout: LIMIT }, async () => {
  const { client, second, open, helpers, claudes, status, said } = await start();
  const [failing, stopped, archived] = [await open("claude"), await open("other"), await open("claude")];
  const working = await open("other");
  await client.sendMessage(working.id, "please wait");
  await client.sendMessage(stopped.id, "please wait");
  await expect.poll(() => second.model.requests.filter((request) => request.includes("please wait"))).toHaveLength(2);

  process.kill(failing.claude, "SIGKILL");
  await expect.poll(async () => (await status(failing.id)).status, { timeout: 10_000 }).toBe("error");
  expect((await status(failing.id)).lastError).toContain("Claude stopped unexpectedly");
  await client.cancelAgent(stopped.id);
  await expect.poll(async () => (await status(stopped.id)).status, { timeout: 10_000 }).toBe("idle");
  await client.archiveAgent(archived.id);
  await expect.poll(() => claudes().map(({ pid }) => pid), { timeout: 10_000 }).not.toContain(archived.claude);

  expect(claudes().map(({ pid }) => pid)).toContain(working.claude);
  expect((await status(working.id)).status).toBe("running");
  second.release();
  expect((await client.waitForFinish(working.id, 30_000)).status).toBe("idle");
  expect(await said(working.id)).toEqual(["Second is here.", "Second is here."]);
  await client.sendMessage(failing.id, "Again");
  expect((await client.waitForFinish(failing.id, 30_000)).status).toBe("idle");
  expect(helpers()).toHaveLength(1);
});

ours("the shared process ends, and every conversation can go on", { timeout: LIMIT }, async () => {
  const { client, first, open, helpers, claudes, status, said } = await start();
  const [working, quiet] = [await open("claude"), await open("other")];
  const sessions = async () => [await status(working.id), await status(quiet.id)].map(({ persistence }) => persistence?.sessionId);
  const before = await sessions();
  await client.sendMessage(working.id, "please wait");
  await expect.poll(() => first.model.requests.some((request) => request.includes("please wait"))).toBe(true);
  const [helper] = helpers();
  process.kill(helper!.pid, "SIGKILL");
  for (const { id } of [working, quiet]) {
    await expect.poll(async () => (await status(id)).status, { timeout: 10_000 }).toBe("error");
    expect((await status(id)).lastError).toContain("Claude's helper ended (signal: 9 (SIGKILL))");
  }
  // Nothing of the old ones stays behind.
  const gone = (pid: number) => () => {
    try {
      process.kill(pid, 0);
      return false;
    } catch {
      return true;
    }
  };
  for (const { claude } of [working, quiet]) await expect.poll(gone(claude), { timeout: 10_000 }).toBe(true);

  first.release();
  for (const { id } of [working, quiet]) {
    await client.sendMessage(id, "Again");
    expect((await client.waitForFinish(id, 30_000)).status).toBe("idle");
  }
  // Both conversations say what happened.
  const why = "Claude's helper ended (signal: 9 (SIGKILL))";
  expect(await said(working.id)).toEqual(["First is here.", `[System Error] ${why}`, "First is here."]);
  const stopped = expect.stringContaining(`[System Error] Claude stopped unexpectedly (${why})`);
  expect(await said(quiet.id)).toEqual(["Second is here.", stopped, "Second is here."]);
  expect(await sessions()).toEqual(before);
  expect(helpers()).toHaveLength(1);
  expect(helpers()[0]!.pid).not.toBe(helper!.pid);
  expect(claudes()).toHaveLength(2);
});

ours("a shared process that hangs is replaced after a conversation cannot be closed", { timeout: LIMIT }, async () => {
  const { client, open, helpers, status } = await start();
  const [closed, other] = [await open("claude"), await open("other")];
  const [helper] = helpers();
  process.kill(helper!.pid, "SIGSTOP");
  await client.archiveAgent(closed.id);
  await expect.poll(async () => (await status(other.id)).status, { timeout: 45_000 }).toBe("error");
  await client.sendMessage(other.id, "Again");
  expect((await client.waitForFinish(other.id, 30_000)).status).toBe("idle");
  expect(helpers()[0]!.pid).not.toBe(helper!.pid);
});
