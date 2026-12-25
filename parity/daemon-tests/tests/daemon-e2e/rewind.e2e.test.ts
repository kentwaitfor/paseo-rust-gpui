// Not from Paseo: 0.22.4 checks this inside of its agent manager and in tests with real providers only.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let paseoHomeRoot: string;

beforeEach(async () => {
  paseoHomeRoot = mkdtempSync(path.join(tmpdir(), "rewind-home-"));
  ctx = await createDaemonTestContext({ paseoHomeRoot });
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(paseoHomeRoot, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}, 60_000);

const create = async (providerOptions?: Record<string, unknown>) =>
  (
    await ctx.client.createAgent({
      provider: "mock",
      // Still there after a restart.
      cwd: paseoHomeRoot,
      title: "Rewind",
      model: "ten-second-stream",
      ...(providerOptions ? { providerOptions } : {}),
    })
  ).id;

/** Sends messages one after the other, and stops each turn. */
async function say(id: string, ...texts: string[]) {
  for (const text of texts) {
    await ctx.client.sendMessage(id, text);
    await ctx.client.cancelAgent(id);
  }
}

const page = (id: string) => ctx.client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });

/** The user's messages, with their ids. */
async function said(id: string) {
  const { entries } = await page(id);
  return entries.flatMap(({ item, seqStart }) =>
    item.type === "user_message" ? [{ text: item.text, id: item.messageId!, seq: seqStart }] : [],
  );
}

const texts = async (id: string) => (await said(id)).map(({ text }) => text);

describe("rewinding", () => {
  test("after a restart, something else has to open the agent first", async () => {
    const id = await create();
    await say(id, "One", "Two");
    const [, two] = await said(id);
    await ctx.cleanup();
    ctx = await createDaemonTestContext({ paseoHomeRoot });
    // Reading it does not count.
    expect(await texts(id)).toEqual(["One", "Two"]);
    await expect(ctx.client.rewindAgent(id, two!.id, "conversation")).rejects.toThrow(`Unknown agent '${id}'`);
    await say(id, "Three");
    const three = (await said(id)).at(-1)!;
    await ctx.client.rewindAgent(id, three.id, "conversation");
    expect(await texts(id)).toEqual(["One", "Two"]);
  }, 60_000);

  test("the conversation ends before the message, also after a restart, and goes on from there", async () => {
    const id = await create();
    await say(id, "One", "Two", "Three");
    const before = await page(id);
    const [, two, three] = await said(id);
    await ctx.client.rewindAgent(id, two!.id, "conversation");
    expect(await texts(id)).toEqual(["One"]);
    const after = await page(id);
    expect(after.epoch).toBe(before.epoch);
    expect(after.window).toEqual({ ...before.window, nextSeq: before.window.nextSeq + 1, maxSeq: before.window.nextSeq });
    expect((await ctx.client.searchAgentTimeline({ agentId: id, query: "Two" })).locations).toEqual([]);
    await expect(ctx.client.rewindAgent(id, three!.id, "conversation")).rejects.toThrow();

    await ctx.cleanup();
    ctx = await createDaemonTestContext({ paseoHomeRoot });
    const restarted = await page(id);
    expect({ ...restarted, requestId: "", agent: null }).toEqual({ ...after, requestId: "", agent: null });
    await say(id, "Four");
    expect(await texts(id)).toEqual(["One", "Four"]);
    expect((await said(id)).at(-1)!.seq).toBeGreaterThan(before.window.nextSeq);
  }, 60_000);

  test("only the files go back, or both", async () => {
    const id = await create();
    await say(id, "One", "Two");
    const [one, two] = await said(id);
    await ctx.client.rewindAgent(id, two!.id, "files");
    expect(await texts(id)).toEqual(["One", "Two"]);
    await ctx.client.rewindAgent(id, one!.id, "both");
    expect(await texts(id)).toEqual([]);
    await say(id, "Three");
    expect(await texts(id)).toEqual(["Three"]);
  }, 60_000);

  test("nothing changes if the provider refuses or does not know the message", async () => {
    const refusing = await create({ mockRewindError: "Not today" });
    await say(refusing, "One");
    const [one] = await said(refusing);
    await expect(ctx.client.rewindAgent(refusing, one!.id, "conversation")).rejects.toThrow("Not today");
    await say(refusing, "Two");
    expect(await texts(refusing)).toEqual(["One", "Two"]);

    const id = await create();
    await say(id, "One");
    await expect(ctx.client.rewindAgent(id, "nobody", "files")).rejects.toThrow(
      "Mock rewind target nobody was not found in session history",
    );
    await expect(ctx.client.rewindAgent(id, "nobody", "conversation")).rejects.toThrow();
    expect(await texts(id)).toEqual(["One"]);
  }, 60_000);

  test("a running turn stops, and a message that waited goes on after it", async () => {
    const id = await create();
    await say(id, "One");
    await ctx.client.sendMessage(id, "Two");
    await ctx.client.sendMessage(id, "Waiting", { activeTurnBehavior: "queue" });
    const two = (await said(id)).at(-1)!;
    expect(two.text).toBe("Two");
    await ctx.client.rewindAgent(id, two.id, "conversation");
    await expect.poll(() => texts(id), { timeout: 10_000 }).toEqual(["One", "Waiting"]);
    await ctx.client.cancelAgent(id);
  }, 60_000);
});
