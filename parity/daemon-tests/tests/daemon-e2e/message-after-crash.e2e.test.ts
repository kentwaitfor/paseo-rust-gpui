import { afterEach, beforeEach, expect, test } from "vitest";
import { execFileSync } from "node:child_process";
import { mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { CodexStandIn } from "../../support/codex-stand-in.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const ECHO = path.join(import.meta.dirname, "..", "..", "stand-ins", "acp-echo-fixture.cjs");

let ctx: DaemonTestContext;
let folder: string;
let pids: string;

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(tmpdir(), "message-after-crash-")));
  pids = path.join(folder, "pids");
  const command = [process.execPath, ECHO, pids];
  ctx = await createDaemonTestContext({ providerOverrides: { echo: { extends: "acp", label: "Echo", command } } });
});

afterEach(async () => {
  await ctx?.cleanup();
  await rm(folder, { recursive: true, force: true });
});

/** The program that answered last. */
async function program(provider: string): Promise<number> {
  if (provider === "codex") return new CodexStandIn(ctx.daemon.userHome).requests("turn/start").at(-1)!.pid;
  return Number((await readFile(pids, "utf8")).trim().split("\n").at(-1));
}

/** Until the system has ended a program. On a busy machine that can take longer than the waits below. */
async function ended(pid: number): Promise<void> {
  const isThere = () => {
    try {
      const state = execFileSync("ps", ["-o", "stat=", "-p", String(pid)], { encoding: "utf8" });
      return !state.trim().startsWith("Z");
    } catch {
      return false;
    }
  };
  while (isThere()) await delay(1);
}

// The daemon needs a moment to clean up after a program. The user does not have to wait for that.
test.each(["codex", "echo"])(
  "a message right after the program of %s was killed gets its answer",
  async (provider) => {
    const { client, daemon } = ctx;
    const { id } = await client.createAgent({ provider, cwd: daemon.workDir, title: "Crashes" });
    await client.sendMessage(id, "Message 0");
    await client.waitForFinish(id, 15_000);

    for (const [index, wait] of [3, 6, 10].entries()) {
      const killed = await program(provider);
      process.kill(killed, "SIGKILL");
      await ended(killed);
      await delay(wait);
      await client.sendMessage(id, `Message ${index + 1}`);
      expect(await client.waitForFinish(id, 15_000)).toMatchObject({ status: "idle", error: null });
      expect(await program(provider)).not.toBe(killed);
    }

    const { entries } = await client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
    const types = ["user_message", "assistant_message"];
    expect(entries.map(({ item }) => item.type)).toEqual([...types, ...types, ...types, ...types]);
    expect(JSON.stringify(entries)).not.toContain("[System Error]");
  },
  60_000,
);
