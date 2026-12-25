// The user hears once about a result that they have not looked at, also if the agent works on by itself afterwards.
import { afterEach, beforeEach, expect, test } from "vitest";
import { owner } from "../../support/agent-tools.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

let daemon: TestDaemon;
let client: DaemonClient;
let notices: { agentId: string; reason: string; shouldNotify: boolean }[];

beforeEach(async () => {
  daemon = await TestDaemon.start();
  client = new DaemonClient({ url: daemon.url });
  await client.connect();
  await client.observeEvents(["agent_attention_required"], { notifications: true }).ready;
  notices = [];
  client.onAgentAttentionRequired(({ agentId, reason, shouldNotify }) => {
    notices.push({ agentId, reason, shouldNotify });
  });
});

afterEach(async () => {
  await client?.close();
  await daemon?.close();
});

/** The user is at the client, and looks at this agent or at none. */
const look = (focusedAgentId: string | null) =>
  client.sendHeartbeat({
    deviceType: "web",
    focusedAgentId,
    lastActivityAt: new Date().toISOString(),
    appVisible: true,
  });

const seen = async (id: string) => (await client.fetchAgent(id))?.agent;

/** A turn that nobody asked for. Returns whether its end notified the user. */
async function ownTurn(id: string): Promise<boolean> {
  const before = notices.length;
  daemon.codex.ownTurn("start");
  await expect.poll(async () => (await seen(id))?.status).toBe("running");
  daemon.codex.ownTurn("end");
  await expect.poll(() => notices.length).toBe(before + 1);
  return notices.at(-1)!.shouldNotify;
}

test("an unread result notifies the user once", async () => {
  const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir });
  look(null);
  await client.sendMessage(id, "Say hello");
  await expect.poll(() => notices).toEqual([{ agentId: id, reason: "finished", shouldNotify: true }]);
  const since = (await seen(id))?.attentionTimestamp;
  expect(since).toBeTruthy();

  expect(await ownTurn(id)).toBe(false);
  expect(await ownTurn(id)).toBe(false);
  expect(await seen(id)).toMatchObject({ attentionReason: "finished", attentionTimestamp: since });

  await client.clearAgentAttention(id);
  expect(await ownTurn(id)).toBe(true);
  expect((await seen(id))?.attentionTimestamp).not.toBe(since);

  await client.sendMessage(id, "Say hello again");
  await expect.poll(() => notices.length).toBe(5);
  expect(notices.at(-1)?.shouldNotify).toBe(true);
});

test("an unread result that came while the user looked still notifies them later", async () => {
  const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir });
  look(id);
  await client.sendMessage(id, "Say hello");
  await expect.poll(() => notices).toEqual([{ agentId: id, reason: "finished", shouldNotify: false }]);
  look(null);
  expect(await ownTurn(id)).toBe(true);
  expect(await ownTurn(id)).toBe(false);
});

test("an agent that waits for another one notifies the user when that one is done", async () => {
  const create = async (title: string) =>
    (await client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "full-access", title })).id;
  const [boss, helper] = [await create("Boss"), await create("Helper")];
  look(null);
  await client.sendMessage(helper, "HOLD_CHILD");
  await expect.poll(async () => (await seen(helper))?.status).toBe("running");
  const tools = await owner(daemon, boss);
  await tools.call("subscribe_agent", { agentId: helper });
  await expect.poll(async () => (await seen(boss))?.waitingOn).toBe(1);

  const ofBoss = () => notices.filter(({ agentId }) => agentId === boss);
  await client.sendMessage(boss, "Say that you wait");
  await expect.poll(async () => (await seen(boss))?.attentionReason).toBe("finished");
  await new Promise((resolve) => setTimeout(resolve, 500));
  expect(ofBoss()).toEqual([]);

  await client.cancelAgent(helper);
  await expect.poll(() => ofBoss(), { timeout: 10_000 }).toEqual([{ agentId: boss, reason: "finished", shouldNotify: true }]);
});
