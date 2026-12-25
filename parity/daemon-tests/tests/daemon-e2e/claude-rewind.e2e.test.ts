// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/claude-rewind.real.e2e.test.ts and
// rewind-user-message-dedupe-claude.real.e2e.test.ts. What changed:
// - The real `claude` runs with a scripted model, so a prompt says itself which file the model writes.
// - The tests under "what else Paseo does" are not from Paseo.
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import {
  fetchTimelineItems,
  fileExists,
  textsOf,
  type TimelineItem,
  userMessageIdForToken,
} from "../../support/rewind-helpers.ts";

interface ClaudeRewindSession {
  agentId: string;
  cwd: string;
}

interface ClaudeTurnSpec {
  promptToken: string;
  fileName: string;
  content: string;
}

interface RewindCase {
  name: string;
  turnCount: number;
  rewindTurn: number;
  mode: "both" | "conversation" | "files";
}

const TURN_TIMEOUT_MS = 20_000;
const UUID = /^[a-f0-9-]{36}$/;

const MATRIX: RewindCase[] = (["both", "conversation", "files"] as const).flatMap((mode) => [
  { name: `single-turn session, rewind only user message, ${mode}`, turnCount: 1, rewindTurn: 1, mode },
  { name: `two-turn session, rewind user #1, ${mode}`, turnCount: 2, rewindTurn: 1, mode },
  { name: `two-turn session, rewind user #2, ${mode}`, turnCount: 2, rewindTurn: 2, mode },
  { name: `three-turn session, rewind user #1, ${mode}`, turnCount: 3, rewindTurn: 1, mode },
  { name: `three-turn session, rewind user #2, ${mode}`, turnCount: 3, rewindTurn: 2, mode },
  { name: `three-turn session, rewind user #3, ${mode}`, turnCount: 3, rewindTurn: 3, mode },
]);

let root: string;
let ctx: DaemonTestContext;

const start = () =>
  createDaemonTestContext({ claude: true, paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") });

beforeAll(async () => {
  root = mkdtempSync(path.join(tmpdir(), "claude-rewind-"));
  ctx = await start();
}, 60_000);

afterAll(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}, 60_000);

/** An agent in a folder of its own. */
async function launchClaudeRewindSession(title: string): Promise<ClaudeRewindSession> {
  const cwd = mkdtempSync(path.join(root, "project-"));
  writeFileSync(path.join(cwd, "baseline.txt"), "BASE\n", "utf8");
  const agent = await ctx.client.createAgent({ provider: "claude", cwd, title, modeId: "bypassPermissions" });
  return { agentId: agent.id, cwd };
}

function buildTurns({ mode, turnCount, rewindTurn }: RewindCase): ClaudeTurnSpec[] {
  return Array.from({ length: turnCount }, (_, offset) => ({
    promptToken: `turn-${offset + 1}-of-${mode}-${turnCount}-${rewindTurn}`,
    fileName: `turn-${offset + 1}.txt`,
    content: `turn ${offset + 1} preserved content of turn-${offset + 1}-of-${mode}-${turnCount}-${rewindTurn}\n`,
  }));
}

const writePrompt = (session: ClaudeRewindSession, fileName: string, content: string) =>
  `TOOL Write ${JSON.stringify({ file_path: path.join(session.cwd, fileName), content })}`;

async function say(session: ClaudeRewindSession, prompt: string): Promise<void> {
  await ctx.client.sendMessage(session.agentId, prompt);
  const finish = await ctx.client.waitForFinish(session.agentId, TURN_TIMEOUT_MS);
  expect(finish.status).toBe("idle");
  expect(finish.final?.lastError).toBeUndefined();
}

async function write(session: ClaudeRewindSession, fileName: string, content: string): Promise<void> {
  await say(session, writePrompt(session, fileName, content));
  await expect(fileExists(path.join(session.cwd, fileName))).resolves.toBe(true);
}

async function runtimeSessionId(session: ClaudeRewindSession): Promise<string> {
  const snapshot = await ctx.client.fetchAgent({ agentId: session.agentId });
  const id = snapshot?.agent.runtimeInfo?.sessionId ?? snapshot?.agent.persistence?.sessionId;
  expect(id).toMatch(UUID);
  return id!;
}

const timeline = (session: ClaudeRewindSession) => fetchTimelineItems(ctx.client, session.agentId);

/** The files of the project, with what is in them. */
function files({ cwd }: ClaudeRewindSession): Record<string, string> {
  return Object.fromEntries(
    readdirSync(cwd)
      .sort()
      .map((name) => [name, readFileSync(path.join(cwd, name), "utf8")]),
  );
}

const lastAnswer = async (session: ClaudeRewindSession) =>
  textsOf(await timeline(session), "assistant_message").at(-1);

describe("daemon E2E (claude with a scripted model) - rewind", () => {
  test.each(MATRIX)(
    "$name",
    async (scenario) => {
      const { mode, turnCount, rewindTurn } = scenario;
      const session = await launchClaudeRewindSession(`claude-rewind-${mode}-${turnCount}-${rewindTurn}`);
      const turns = buildTurns(scenario);
      const prompt = (turn: ClaudeTurnSpec) => writePrompt(session, turn.fileName, turn.content);
      for (const turn of turns) await write(session, turn.fileName, turn.content);

      const targetMessageId = userMessageIdForToken(await timeline(session), turns[rewindTurn - 1]!.promptToken);
      const sessionIdBefore = await runtimeSessionId(session);

      await ctx.client.rewindAgent(session.agentId, targetMessageId, mode);

      const items: TimelineItem[] = await timeline(session);
      const sessionIdAfter = await runtimeSessionId(session);
      const kept = turns.slice(0, rewindTurn - 1);
      const keptConversation = mode === "files" ? turns : kept;
      const keptFiles = mode === "conversation" ? turns : kept;

      expect(textsOf(items, "user_message")).toEqual(keptConversation.map(prompt));
      // The scripted model says something before it writes, and once more after it.
      expect(textsOf(items, "assistant_message")).toHaveLength(2 * keptConversation.length);
      expect(files(session)).toEqual({
        "baseline.txt": "BASE\n",
        ...Object.fromEntries(keptFiles.map((turn) => [turn.fileName, turn.content])),
      });

      if (mode === "files") expect(sessionIdAfter).toBe(sessionIdBefore);
      else expect(sessionIdAfter).not.toBe(sessionIdBefore);

      const snapshot = await ctx.client.fetchAgent({ agentId: session.agentId });
      expect(snapshot?.agent.status).toBe("idle");
      expect(snapshot?.agent.pendingPermissions).toEqual([]);
    },
    60_000,
  );

  // Paseo's own test expects one message about the new session. Its daemon does not send that any more.
  test("does not switch the session again when the conversation goes on after a rewind", async () => {
    const session = await launchClaudeRewindSession("claude-rewind-no-session-roundtrip");
    const sessionSwitches: string[] = [];
    const unsubscribe = ctx.client.subscribeAgentTimeline(session.agentId, (message) => {
      if (message.type !== "agent_stream" || message.payload.event.type !== "timeline") return;
      const { item } = message.payload.event;
      if (item.type === "assistant_message" && item.text.startsWith("Claude switched to a new session:")) {
        sessionSwitches.push(item.text);
      }
    });
    try {
      await say(session, "PASEO_RW_NO_ROUNDTRIP_T1");
      await say(session, "PASEO_RW_NO_ROUNDTRIP_T2");
      const targetMessageId = userMessageIdForToken(await timeline(session), "PASEO_RW_NO_ROUNDTRIP_T2");
      const sessionIdBeforeRewind = await runtimeSessionId(session);

      await ctx.client.rewindAgent(session.agentId, targetMessageId, "conversation");
      const forkedSessionId = await runtimeSessionId(session);
      expect(forkedSessionId).not.toBe(sessionIdBeforeRewind);

      await say(session, "PASEO_RW_NO_ROUNDTRIP_T3");

      expect(await runtimeSessionId(session)).toBe(forkedSessionId);
      expect(sessionSwitches).toEqual([]);
    } finally {
      unsubscribe();
    }
  }, 60_000);

  test("emits /rewind user message once in persisted timeline", async () => {
    const session = await launchClaudeRewindSession("rewind-user-message-dedupe");
    await say(session, "READY");
    await ctx.client.sendMessage(session.agentId, "/rewind");
    const rewindResult = await ctx.client.waitForFinish(session.agentId, TURN_TIMEOUT_MS);
    expect(rewindResult.status).not.toBe("timeout");
    const messages = textsOf(await timeline(session), "user_message");
    expect(messages.filter((text) => text.trim() === "/rewind")).toHaveLength(1);
  }, 60_000);
});

describe("what else Paseo does", () => {
  test("files that are changed twice go back one step at a time, and forward again", async () => {
    const session = await launchClaudeRewindSession("steps");
    await write(session, "a.txt", "first");
    await write(session, "a.txt", "second");
    await write(session, "a.txt", "third");
    const [one, , three] = (await timeline(session)).filter((item) => item.type === "user_message");
    await ctx.client.rewindAgent(session.agentId, three!.messageId!, "files");
    expect(files(session)["a.txt"]).toBe("second");
    await ctx.client.rewindAgent(session.agentId, one!.messageId!, "files");
    expect(files(session)).toEqual({ "baseline.txt": "BASE\n" });
    await ctx.client.rewindAgent(session.agentId, three!.messageId!, "files");
    expect(files(session)["a.txt"]).toBe("second");
  }, 60_000);

  test("changes by hand are lost in the files that Claude wrote, and stay in all others", async () => {
    const session = await launchClaudeRewindSession("by hand");
    await write(session, "a.txt", "first");
    await write(session, "a.txt", "second");
    const [one, two] = (await timeline(session)).filter((item) => item.type === "user_message");
    const change = (name: string) => writeFileSync(path.join(session.cwd, name), "by hand");
    for (const name of ["a.txt", "baseline.txt", "new.txt"]) change(name);
    await ctx.client.rewindAgent(session.agentId, two!.messageId!, "files");
    expect(files(session)).toEqual({ "a.txt": "first", "baseline.txt": "by hand", "new.txt": "by hand" });
    change("a.txt");
    await ctx.client.rewindAgent(session.agentId, one!.messageId!, "files");
    expect(files(session)).toEqual({ "baseline.txt": "by hand", "new.txt": "by hand" });
  }, 60_000);

  test("nothing changes if Claude Code has no checkpoint for the message", async () => {
    const session = await launchClaudeRewindSession("no checkpoint");
    await write(session, "a.txt", "first");
    const before = await runtimeSessionId(session);
    for (const mode of ["files", "both"] as const) {
      const unknown = "00000000-0000-4000-8000-000000000000";
      await expect(ctx.client.rewindAgent(session.agentId, unknown, mode)).rejects.toThrow();
    }
    expect(files(session)).toEqual({ "a.txt": "first", "baseline.txt": "BASE\n" });
    expect(await runtimeSessionId(session)).toBe(before);
    expect(textsOf(await timeline(session), "user_message")).toHaveLength(1);
  }, 60_000);

  test("a typed /rewind takes back the files of the last message that has a checkpoint, and says so", async () => {
    const session = await launchClaudeRewindSession("typed");
    await write(session, "a.txt", "first");
    await write(session, "b.txt", "second");
    await say(session, "/rewind");
    expect(files(session)).toEqual({ "a.txt": "first", "baseline.txt": "BASE\n" });
    // This is Claude Code's name for the message, which the apps do not know.
    expect(await lastAnswer(session)).toMatch(/^Rewound tracked files to message [a-f0-9-]{36}\.$/);

    await ctx.client.sendMessage(session.agentId, "/rewind nonsense");
    expect(await ctx.client.waitForFinish(session.agentId, TURN_TIMEOUT_MS)).toMatchObject({
      status: "error",
      error: "Invalid message UUID. Usage: /rewind <user_message_uuid> or /rewind",
    });
  }, 60_000);

  test("a message that was sent into a running turn goes alone", async () => {
    const session = await launchClaudeRewindSession("steered");
    await ctx.client.sendMessage(session.agentId, "RUN sleep 3");
    await expect
      .poll(async () => (await timeline(session)).some((item) => item.type === "tool_call"), { timeout: 10_000 })
      .toBe(true);
    await ctx.client.sendMessage(session.agentId, "steered", { activeTurnBehavior: "steer" });
    expect((await ctx.client.waitForFinish(session.agentId, TURN_TIMEOUT_MS)).status).toBe("idle");
    await ctx.client.rewindAgent(
      session.agentId,
      userMessageIdForToken(await timeline(session), "steered"),
      "conversation",
    );
    expect(textsOf(await timeline(session), "user_message")).toEqual(["RUN sleep 3"]);
    await say(session, "after it");
  }, 60_000);

  test("a conversation from before a restart goes back too, and Claude no longer knows the rest", async () => {
    const session = await launchClaudeRewindSession("restart");
    await write(session, "a.txt", "first");
    await write(session, "b.txt", "second");
    await ctx.cleanup();
    ctx = await start();
    await say(session, "third");
    const second = userMessageIdForToken(await timeline(session), "b.txt");
    await ctx.client.rewindAgent(session.agentId, second, "both");
    expect(files(session)).toEqual({ "a.txt": "first", "baseline.txt": "BASE\n" });
    expect(textsOf(await timeline(session), "user_message")).toHaveLength(1);
    const forked = await runtimeSessionId(session);

    await ctx.cleanup();
    ctx = await start();
    await say(session, "fourth");
    expect(await runtimeSessionId(session)).toBe(forked);
  }, 90_000);
});
