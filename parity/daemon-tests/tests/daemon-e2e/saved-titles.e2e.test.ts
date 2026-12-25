import { afterEach, beforeEach, expect, test } from "vitest";
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { owner } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { readSavedAgent } from "../../support/saved-state.ts";

let ctx: DaemonTestContext;
let folder: string;

const start = () =>
  createDaemonTestContext({
    claude: true,
    paseoHomeRoot: path.join(folder, "home"),
    workDir: path.join(folder, "work"),
  });

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(tmpdir(), "saved-titles-")));
  ctx = await start();
});

afterEach(async () => {
  await ctx?.cleanup();
  await rm(folder, { recursive: true, force: true });
});

async function say(id: string, text: string): Promise<void> {
  await ctx.client.sendMessage(id, text);
  expect((await ctx.client.waitForFinish(id, 20_000)).status).toBe("idle");
}

const titleOf = async (id: string) => (await ctx.client.fetchAgent({ agentId: id }))?.agent.title;

/** Waits until the title that is saved with the provider's conversation is this one. */
async function expectSaved(id: string, title: string | null | undefined): Promise<void> {
  const saved = () => {
    const metadata = readSavedAgent(ctx.daemon.paseoHome, id)?.persistence?.metadata;
    return metadata ? { title: metadata.title } : "nothing";
  };
  await expect.poll(saved, { timeout: 5_000 }).toStrictEqual({ title });
}

// Claude's part leaves out a title that nobody chose, and Codex's part says `null`.
test.each([
  { provider: "claude", other: "codex", unchosen: undefined },
  { provider: "codex", other: "claude", unchosen: null },
])(
  "a conversation with $provider keeps the title that somebody chose when it began",
  async ({ provider, other, unchosen }) => {
    const cwd = ctx.daemon.workDir;
    const named = (await ctx.client.createAgent({ provider, cwd, title: " Given " })).id;
    const unnamed = (await ctx.client.createAgent({ provider, cwd })).id;
    for (const id of [named, unnamed]) await say(id, "First words");
    expect([await titleOf(named), await titleOf(unnamed)]).toEqual(["Given", "First words"]);
    await expectSaved(named, "Given");
    await expectSaved(unnamed, unchosen);

    for (const id of [named, unnamed]) await ctx.client.updateAgent(id, { name: "Renamed" });
    await ctx.cleanup();
    ctx = await start();
    for (const id of [named, unnamed]) await say(id, "More");
    expect([await titleOf(named), await titleOf(unnamed)]).toEqual(["Renamed", "Renamed"]);
    await expectSaved(named, "Given");
    await expectSaved(unnamed, unchosen);

    // For another provider it is a new conversation, so that one gets the title of now.
    await ctx.client.switchAgentProvider(named, { provider: other, text: "Go on", messageId: "moves" });
    await ctx.client.waitForFinish(named, 20_000);
    await expectSaved(named, "Renamed");
  },
  90_000,
);

test("the title of an agent that another one made counts as chosen", async () => {
  const cwd = ctx.daemon.workDir;
  const lead = await ctx.client.createAgent({ provider: "codex", cwd, title: "Lead" });
  const tools = await owner(ctx.daemon, lead.id);
  const made = await tools.call("create_agent", { provider: "codex/gpt-5.4", title: "Child", initialPrompt: "Work" });
  await expectSaved((made.structuredContent as { agentId: string }).agentId, "Child");
}, 60_000);
