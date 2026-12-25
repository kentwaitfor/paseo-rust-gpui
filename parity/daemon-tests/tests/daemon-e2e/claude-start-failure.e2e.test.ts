// Not from Paseo: 0.22.4 checks this inside of its Claude adapter only.
import { chmodSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let root: string;
let ctx: DaemonTestContext;

beforeEach(() => {
  root = mkdtempSync(path.join(tmpdir(), "claude-start-failure-"));
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}, 60_000);

/** What the agent shows after a message. */
async function say(id: string, text: string) {
  await ctx.client.sendMessage(id, text);
  const { status, error } = await ctx.client.waitForFinish(id, 20_000);
  return { status, error, last: await lastItem(id) };
}

async function lastItem(id: string) {
  const { entries } = await ctx.client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
  const item = entries.at(-1)?.item;
  return item?.type === "assistant_message" ? item.text : item?.type;
}

/** An agent whose `claude` only knows its version, and otherwise runs this script. */
async function agentWith(script: string, version = "2.1.400") {
  const program = path.join(root, "claude.sh");
  const lines = ["#!/bin/sh", `case "$*" in *--version*) echo "${version} (Claude Code)"; exit 0;; esac`, script, ""];
  writeFileSync(program, lines.join("\n"));
  chmodSync(program, 0o755);
  ctx = await createDaemonTestContext({ providerOverrides: { claude: { command: [program] } } });
  return (await ctx.client.createAgent({ provider: "claude", cwd: ctx.daemon.workDir, title: "Broken" })).id;
}

describe("a claude that ends while it starts", () => {
  test.each(["2.1.200", "2.1.400"])("fails the turn and shows its last words (%s)", async (version) => {
    const id = await agentWith("echo Something is bad >&2; exit 3", version);
    const error = "Claude Code process exited with code 3";
    const last = `[System Error] ${error}\n\ncode: 3\n\nSomething is bad`;
    expect(await say(id, "one")).toEqual({ status: "error", error, last });
    expect(await say(id, "two")).toEqual({ status: "error", error, last });
    // A notice about skipped tool servers only comes once it runs.
    const { entries } = await ctx.client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
    expect(entries.map(({ item }) => item.type)).toEqual([
      "user_message",
      "assistant_message",
      "user_message",
      "assistant_message",
    ]);
  }, 60_000);

  test("fails the agent also if nobody sent a message", async () => {
    const id = await agentWith("kill -9 $$");
    const { error } = await ctx.client.listCommands(id);
    expect(error).toBe("Claude Code process terminated by signal SIGKILL");
    await expect
      .poll(() => lastItem(id))
      .toBe(
        "[System Error] Claude stopped unexpectedly (signal SIGKILL). Any background shells, monitors or other work " +
          "it had running were terminated with it.",
      );
    expect((await ctx.client.fetchAgent({ agentId: id }))?.agent.status).toBe("error");
  }, 60_000);

  test("says where it looked for a conversation that is gone", async () => {
    const start = () =>
      createDaemonTestContext({
        claude: true,
        paseoHomeRoot: path.join(root, "home"),
        workDir: path.join(root, "work"),
      });
    ctx = await start();
    const { id } = await ctx.client.createAgent({ provider: "claude", cwd: ctx.daemon.workDir, title: "Gone" });
    expect(await say(id, "one")).toMatchObject({ status: "idle" });
    const session = (await ctx.client.fetchAgent({ agentId: id }))?.agent.persistence?.sessionId;
    await ctx.cleanup();
    const saved = readdirSync(root, { recursive: true, encoding: "utf8" }).filter((file) =>
      file.endsWith(`${session}.jsonl`),
    );
    expect(saved).toHaveLength(1);
    rmSync(path.join(root, saved[0]!));

    ctx = await start();
    const error =
      `Claude Code returned an error result: No conversation found with session ID: ${session} ` +
      `(Claude config dir: ${path.join(root, "home", ".claude")})`;
    expect(await say(id, "two")).toMatchObject({ status: "error", error });
    expect((await ctx.client.fetchAgent({ agentId: id }))?.agent.persistence?.sessionId).toBe(session);
  }, 90_000);
});
