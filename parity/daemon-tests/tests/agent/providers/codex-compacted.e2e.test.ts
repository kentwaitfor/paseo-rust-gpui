// Not from Paseo. Codex can tell that it made a conversation shorter in two ways, and in any order.
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(() => ctx.cleanup(), 60_000);

/** What a new conversation shows about it after this message. See `compactWith` for the steps. */
async function shown(message: string, steps: string[], count: number): Promise<string[]> {
  const agent = { provider: "codex", cwd: ctx.daemon.workDir, modeId: "full-access", title: "Shorter" };
  const { id } = await ctx.client.createAgent(agent);
  ctx.daemon.codex.compactWith(...steps);
  if (message === "/compact") {
    await ctx.client.sendMessage(id, "hello");
    await ctx.client.waitForFinish(id, 30_000);
  }
  await ctx.client.sendMessage(id, message);
  const rows = async () => {
    const { entries } = await ctx.client.fetchAgentTimeline(id, { limit: 0 });
    return entries.flatMap(({ item }) =>
      item.type === "compaction" ? [[item.status, item.trigger].filter(Boolean).join(" ")] : [],
    );
  };
  await expect.poll(async () => (await rows()).length).toBeGreaterThanOrEqual(count);
  // Nothing more may follow.
  await new Promise((resolve) => setTimeout(resolve, 200));
  return rows();
}

test.each<[string[], string[]]>([
  [["start a", "news"], ["loading", "completed"]],
  [["start a", "news", "end a"], ["loading", "completed"]],
  [["start a", "end a", "news"], ["loading", "completed"]],
  [["news"], ["completed"]],
  [["news", "end a"], ["completed"]],
  [["start a", "start b", "news", "end a", "end b", "news"], ["loading", "loading", "completed", "completed"]],
  [["start a", "start b", "end c", "news"], ["loading", "loading", "completed", "completed"]],
  [["over", "news"], ["completed"]],
  // Paseo shows these ends twice.
  [["start a", "over", "end a"], ["loading", "completed", "completed"]],
  [["start a", "end a", "over", "news"], ["loading", "completed", "completed"]],
])("%j in a turn", async (steps, expected) => {
  expect(await shown("COMPACT", steps, expected.length)).toEqual(expected);
}, 30_000);

test("the first one after /compact is the user's, however it is told", async () => {
  expect(await shown("/compact", ["news", "news"], 2)).toEqual(["completed manual", "completed"]);
  expect(await shown("/compact", ["start a", "news", "end a"], 2)).toEqual(["loading manual", "completed manual"]);
}, 60_000);
