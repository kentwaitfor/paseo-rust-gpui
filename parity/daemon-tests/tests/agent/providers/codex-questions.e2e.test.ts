// Not from Paseo. Checks the questions that Codex asks without waiting for the answer.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { isRunning } from "../../../support/codex-stand-in.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";

let root: string;
let ctx: DaemonTestContext;
let id: string;

const start = () =>
  createDaemonTestContext({ paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") });

beforeEach(async () => {
  root = mkdtempSync(path.join(tmpdir(), "codex-questions-"));
  for (const name of ["home", "work"]) mkdirSync(path.join(root, name));
  ctx = await start();
  const agent = { provider: "codex", cwd: ctx.daemon.workDir, modeId: "full-access", title: "Questions" };
  id = (await ctx.client.createAgent(agent)).id;
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(root, { recursive: true, force: true });
}, 60_000);

const allow = (answers: Record<string, string>) => ({ behavior: "allow" as const, updatedInput: { answers } });
const deny = { behavior: "deny" as const, message: "Not now" };

async function send(text: string): Promise<string> {
  await ctx.client.sendMessage(id, text);
  return (await ctx.client.waitForFinish(id, 30_000)).status;
}

const waiting = async () => (await ctx.client.fetchAgent(id))?.agent.pendingPermissions ?? [];

/** The questions that wait, by their first words. */
const titles = async () =>
  (await waiting()).map(({ input }) => (input as { questions: { question: string }[] }).questions[0]?.question);

async function answer(question: string, response: ReturnType<typeof allow> | typeof deny): Promise<void> {
  const place = (await titles()).indexOf(question);
  await ctx.client.respondToPermissionAndWait(id, (await waiting())[place]!.id, response, 15_000);
}

/** What the conversation shows, without the agent's replies. */
async function shown(): Promise<string[]> {
  const { entries } = await ctx.client.fetchAgentTimeline(id, { limit: 0 });
  return entries.flatMap(({ item }) => {
    if (item.type === "user_message") return [`user: ${item.text}`];
    if (item.type !== "tool_call" || item.detail.type !== "plain_text") return [];
    expect(item).toMatchObject({ name: "request_user_input_async", status: "completed", error: null });
    return [`question: ${item.detail.text}`];
  });
}

describe("a question that Codex does not wait for", () => {
  test("the answers begin a new turn", async () => {
    expect(await send("ASK Which color? | red | blue\nASK Why?")).toBe("permission");
    const asked = [
      { id: "0", header: "Question 1", question: "Which color?", options: [{ label: "red" }, { label: "blue" }], isOther: true },
      { id: "1", header: "Question 2", question: "Why?", options: [], isOther: true },
    ];
    expect(await waiting()).toEqual([
      {
        id: expect.stringMatching(/^permission-ask_/),
        provider: "codex",
        name: "request_user_input_async",
        kind: "question",
        title: "Question",
        input: { questions: asked },
      },
    ]);

    await expect(answer("Which color?", allow({ "0": "red" }))).rejects.toThrow("Answer Question 2 before submitting");
    await answer("Which color?", allow({ "0": " red ", "Question 2": "It is /warm" }));
    const text = "Answers to your questions:\n\nWhich color?\nred\n\nWhy?\nIt is /warm";
    await expect.poll(() => ctx.daemon.codex.prompts().at(-1)).toBe(text);
    expect((await ctx.client.waitForFinish(id, 30_000)).status).toBe("idle");
    expect(await shown()).toEqual([
      "user: ASK Which color? | red | blue\nASK Why?",
      "question: Which color?\nred, blue\n\nWhy?",
      "question: Which color?\nred\n\nWhy?\nIt is /warm",
      `user: ${text}`,
    ]);
  }, 60_000);

  test("a message or another question leaves it open, until the user dismisses it", async () => {
    await send("ASK One?");
    expect(await send("hello")).toBe("permission");
    await send("ASK Two? | a");
    expect(await titles()).toEqual(["One?", "Two?"]);
    const turns = ctx.daemon.codex.prompts().length;
    await answer("One?", deny);
    expect(await titles()).toEqual(["Two?"]);
    expect((await shown()).at(-1)).toBe("question: One?\n\nDismissed");
    expect(ctx.daemon.codex.prompts()).toHaveLength(turns);
  }, 60_000);

  test("the answer joins the turn that runs, and the end of that turn dismisses the others", async () => {
    await send("ASK One?");
    await ctx.client.sendMessage(id, "HOLD_CHILD\nASK Two?");
    await expect.poll(titles).toEqual(["One?", "Two?"]);
    const changed = "The active Codex turn changed. Retry sending your answer.";
    await expect(answer("Two?", allow({ "0": "yes" }))).rejects.toThrow(changed);
    expect(await titles()).toEqual(["One?", "Two?"]);

    ctx.daemon.codex.takeSteers();
    await answer("Two?", allow({ "0": "yes" }));
    const text = "Answers to your questions:\n\nTwo?\nyes";
    await expect.poll(async () => (await shown()).at(-1)).toBe(`user: ${text}`);
    const [joined] = ctx.daemon.codex.requests("turn/steer").slice(-1);
    expect(joined?.params.input).toEqual([{ type: "text", text, text_elements: [] }]);
    expect(await titles()).toEqual(["One?"]);

    await ctx.client.cancelAgent(id);
    await expect.poll(titles).toEqual([]);
    expect(await shown()).toEqual([
      "user: ASK One?",
      "question: One?",
      "user: HOLD_CHILD\nASK Two?",
      "question: Two?\nyes",
      `user: ${text}`,
      "question: One?\n\nDismissed",
    ]);
  }, 60_000);

  test("it outlives the program, the daemon and a failed turn, but not going back", async () => {
    await send("ASK One?");
    // Paseo hides it after a failure, and shows it again when it opens the conversation again.
    expect(await send("Emit a turn failure.")).toBe("error");
    expect(await titles()).toEqual([]);
    await send("ASK Two?");
    const { pid } = ctx.daemon.codex.requests("turn/start").at(-1)!;
    process.kill(pid, "SIGKILL");
    await expect.poll(() => isRunning(pid)).toBe(false);
    await new Promise((resolve) => setTimeout(resolve, 500));
    await answer("Two?", allow({ "0": "late" }));
    await expect.poll(() => ctx.daemon.codex.prompts().at(-1)).toContain("late");
    await ctx.client.waitForFinish(id, 30_000);
    await send("ASK Three?");

    await ctx.cleanup();
    ctx = await start();
    expect(await titles()).toEqual([]);
    await ctx.client.refreshAgent(id);
    expect(await titles()).toEqual(["One?", "Three?"]);

    const { entries } = await ctx.client.fetchAgentTimeline(id, { limit: 0 });
    const last = entries.map(({ item }) => item).findLast((item) => item.type === "user_message");
    await ctx.client.rewindAgent(id, last!.messageId!, "conversation");
    expect(await titles()).toEqual(["One?"]);
    await answer("One?", allow({ "0": "end" }));
    await expect.poll(() => ctx.daemon.codex.prompts().at(-1)).toContain("One?\nend");
    await ctx.client.waitForFinish(id, 30_000);
  }, 90_000);
});
