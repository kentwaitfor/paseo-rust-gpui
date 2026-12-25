// Not from Paseo. Checks what happens when a hook of the user refuses a message to Codex.
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let id: string;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
  const agent = { provider: "codex", cwd: ctx.daemon.workDir, modeId: "full-access", title: "Hooks" };
  id = (await ctx.client.createAgent(agent)).id;
});

afterEach(() => ctx.cleanup(), 60_000);

/** Sends a message. Gives how it ended, and what the conversation shows after the message. */
async function send(text: string): Promise<{ status: string; error?: string; rows: string[] }> {
  await ctx.client.sendMessage(id, text);
  const { status } = await ctx.client.waitForFinish(id, 30_000);
  const error = (await ctx.client.fetchAgent(id))?.agent.lastError;
  const { entries } = await ctx.client.fetchAgentTimeline(id, { limit: 0 });
  const items = entries.map(({ item }) => item);
  const last = items.findLastIndex((item) => item.type === "user_message");
  const rows = items.slice(last + 1).map((item) => {
    if (item.type === "notification") return `${item.level}: ${item.message}`;
    return item.type === "assistant_message" ? item.text : item.type;
  });
  return { status, ...(error ? { error } : {}), rows };
}

const DEFAULT = "Prompt rejected by a UserPromptSubmit hook.";

test("a refused message fails the turn with the reason", async () => {
  const why = "No secrets\n\nAsk first";
  const refused = await send("HOOK blocked | feedback: No secrets | warning: Careful | stop: Ask first");
  expect(refused).toMatchObject({ status: "error", error: why });
  expect(refused.rows[0]).toBe(`error: ${why}`);
  // The conversation goes on after it.
  expect(await send("respond with exactly: Fine")).toEqual({ status: "idle", rows: ["Fine"] });
}, 60_000);

test("a hook without a reason gets Paseo's words, unless another hook gives one", async () => {
  expect(await send("HOOK stopped")).toMatchObject({ status: "error", error: DEFAULT });
  const refused = await send("HOOK stopped\nHOOK blocked | error: Broken\nHOOK blocked | error: Again");
  expect(refused).toMatchObject({ status: "error", error: "Broken" });
  expect(refused.rows.slice(0, 3)).toEqual([`error: ${DEFAULT}`, "error: Broken", "error: Again"]);
}, 60_000);

test("Codex goes on when it took the message, or when the hook refused nothing", async () => {
  const later = await send("hello\nHOOK blocked | feedback: Not this one");
  expect(later).toEqual({ status: "idle", rows: ["error: Not this one", "Hello world"] });
  const taken = await send("HOOK blocked | feedback: Hm\nTAKEN");
  expect(taken).toMatchObject({ status: "idle" });
  expect(taken.rows.at(-1)).toBe("Hello world");
  const passed = await send("hello\nHOOK completed | feedback: Good");
  expect(passed).toEqual({ status: "idle", rows: ["Hello world"] });
}, 60_000);
