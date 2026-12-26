// From Paseo 0.22.4, packages/server/src/server/agent/mcp-parity.e2e.test.ts and agent-mcp.e2e.test.ts. The daemon is a
// program here, so what a provider got is what its stand-in was asked.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { type Fields, owner, Tools, url } from "../../support/agent-tools.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import type { TestDaemonOptions } from "../../support/daemon-program.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { changeDatabase, changeSavedAgent, readSavedAgent } from "../../support/saved-state.ts";

const CHILD = { title: "Child", provider: "codex/gpt-5.4", initialPrompt: "Say hello" };

describe("the tools for agents", { timeout: 60_000 }, () => {
  const cleanups: (() => Promise<void> | void)[] = [];

  afterEach(async () => {
    while (cleanups.length > 0) await cleanups.pop()!();
  });

  function folder(): string {
    const made = mkdtempSync(path.join(tmpdir(), "agent-tool-details-"));
    cleanups.push(() => rmSync(made, { recursive: true, force: true }));
    return made;
  }

  async function start(options?: TestDaemonOptions): Promise<DaemonTestContext> {
    const context = await createDaemonTestContext(options);
    cleanups.push(context.cleanup);
    return context;
  }

  async function agent({ client, daemon }: DaemonTestContext, more: Fields = {}) {
    const { id } = await client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "auto", ...more });
    return { id, tools: await owner(daemon, id) };
  }

  /** The secret of the newest agent. */
  function secretOf({ daemon }: DaemonTestContext): string {
    const opened = daemon.codex.requests("thread/start", "thread/resume").filter(({ params }) => !params.ephemeral);
    const config = opened.at(-1)!.params.config as Record<string, { http_headers: Record<string, string> }>;
    return config["mcp_servers.paseo"]!.http_headers.Authorization!.replace("Bearer ", "");
  }

  /** The rows about other agents in an agent's conversation. */
  async function notices({ client }: DaemonTestContext, id: string, name: string) {
    const { entries } = await client.fetchAgentTimeline(id, { limit: 0 });
    const calls = entries.map(({ item }) => item as { type: string; name?: string; detail: Fields });
    return calls.filter((item) => item.type === "tool_call" && item.name === name).map(({ detail }) => detail);
  }

  async function runs({ client }: DaemonTestContext, id: string): Promise<void> {
    await expect.poll(async () => (await client.fetchAgent(id))?.agent.status).toBe("running");
  }

  test("finish notification reflects a local rename after reload", async () => {
    const context = await start();
    const { client } = context;
    const parent = await agent(context);
    const child = await agent(context, { title: "Original name" });
    await parent.tools.use("subscribe_agent", { agentId: child.id });
    await client.updateAgent(child.id, { name: "Renamed child" });
    await client.refreshAgent(child.id);
    await parent.tools.use("send_agent_prompt", { agentId: child.id, prompt: "say done and stop" });
    await expect.poll(() => notices(context, parent.id, "agent_finished"), { timeout: 10_000 }).toHaveLength(1);
    const [notice] = await notices(context, parent.id, "agent_finished");
    expect(notice).toMatchObject({ label: "Renamed child", text: expect.stringContaining("(Renamed child) finished.") });
  });

  test("queued messages identify the renamed sender", async () => {
    const context = await start();
    const { client, daemon } = context;
    const sender = await agent(context, { title: "Original sender" });
    await sender.tools.use("update_agent", { agentId: sender.id, name: "Renamed sender" });
    const expectSender = async (text: string) => {
      const heard = () => daemon.codex.prompts().find((prompt) => prompt.includes(text));
      await expect.poll(heard, { timeout: 10_000 }).toContain("Renamed sender");
      expect(heard()).toContain(sender.id);
      expect(heard()).not.toContain("Original sender");
    };
    const made = await sender.tools.use("create_agent", { ...CHILD, initialPrompt: "First task" });
    const agentId = made.agentId as string;
    await expectSender("First task");
    await client.waitForFinish(agentId, 10_000);
    await sender.tools.use("send_agent_prompt", { agentId, prompt: "Second task", activeTurnBehavior: "queue" });
    await expectSender("Second task");
    await client.sendAgentMessage(agentId, "Third task", { sourceAgentId: sender.id });
    await expectSender("Third task");
  });

  test("agents get features and labels, also later", async () => {
    const context = await start();
    const { client, daemon } = context;
    const user = await owner(daemon);
    const lead = await agent(context);
    const features = async (agentId: unknown) => {
      const { snapshot } = await user.use("get_agent_status", { agentId });
      const all = (snapshot as { features: { id: string; value: unknown }[] }).features;
      return Object.fromEntries(all.map(({ id, value }) => [id, value]));
    };
    const { workspaceId } = (await client.fetchAgent(lead.id))!.agent;
    const settings = { modeId: "auto", features: { service_tier: "flex" } };
    for (const [tools, more] of [[user, { workspaceId }], [lead.tools, {}]] as const) {
      const made = await tools.use("create_agent", { ...CHILD, ...more, labels: { team: "infra" }, settings });
      const agentId = made.agentId as string;
      expect(await features(agentId)).toMatchObject({ service_tier: "flex" });
      expect((await client.fetchAgent(agentId))?.agent.labels).toMatchObject({ team: "infra" });
      await client.waitForFinish(agentId, 10_000);
      const change = { name: "Renamed", labels: { surface: "mcp" }, settings: { features: { service_tier: "default" } } };
      expect(await user.use("update_agent", { agentId, ...change })).toEqual({ success: true });
      expect(await features(agentId)).toMatchObject({ service_tier: "default" });
      const { title, labels } = (await client.fetchAgent(agentId))!.agent;
      expect({ title, labels }).toMatchObject({ title: "Renamed", labels: { team: "infra", surface: "mcp" } });
    }
  });

  test("a background subagent stays out of default lists, notifies its parent and archives with it", async () => {
    const context = await start();
    const { client } = context;
    const parent = await agent(context, { title: "Background parent" });
    const more = { subscribe: true, background: true, settings: { modeId: "full-access" } };
    const made = await parent.tools.use("create_agent", { ...CHILD, ...more });
    const id = made.agentId as string;
    const { workspaceId } = (await client.fetchAgent(parent.id))!.agent;
    const labels = { "paseo.parent-agent-id": parent.id };
    expect((await client.fetchAgent(id))?.agent).toMatchObject({ background: true, workspaceId, labels });
    const listed = async (filter?: { includeBackground: boolean }) =>
      (await client.fetchAgents({ filter })).entries.map((entry) => entry.agent.id);
    expect(await listed()).not.toContain(id);
    expect(await listed({ includeBackground: true })).toContain(id);

    await expect.poll(() => notices(context, parent.id, "agent_finished"), { timeout: 10_000 }).toHaveLength(1);
    expect((await client.fetchAgent(id))?.agent.requiresAttention).toBe(false);
    await client.waitForFinish(parent.id, 10_000);
    await client.archiveAgent(parent.id);
    await expect.poll(async () => (await client.fetchAgent(id))?.agent.archivedAt, { timeout: 10_000 }).toBeTruthy();
  });

  test("update_agent and set_agent_mode change settings on a closed agent (#12952)", async () => {
    const context = await start();
    const { client, daemon } = context;
    const user = await owner(daemon);
    const { id: agentId } = await agent(context);
    const mode = async () => (await client.fetchAgent(agentId))?.agent.currentModeId;
    await client.sendMessage(agentId, "Say hello");
    await client.waitForFinish(agentId, 10_000);
    await user.use("update_agent", { agentId, settings: { modeId: "auto-review" } });
    expect(await mode()).toBe("auto-review");

    await user.use("kill_agent", { agentId });
    await expect.poll(async () => (await client.fetchAgent(agentId))?.agent.status).toBe("closed");
    await user.use("update_agent", { agentId, settings: { modeId: "auto" } });
    expect(await mode()).toBe("auto");
    await user.use("kill_agent", { agentId });
    await user.use("set_agent_mode", { agentId, modeId: "full-access" });
    expect(await mode()).toBe("full-access");
  });

  test("tool settings saved by a client change the agent's MCP catalog without a restart", async () => {
    const context = await start();
    await agent(context);
    const tools = new Tools(url(context.daemon), secretOf(context));
    expect(await tools.names()).toEqual(expect.arrayContaining(["create_agent", "create_schedule"]));
    await context.client.patchDaemonConfig({ tools: { groups: { schedules: false } } });
    const withoutSchedules = await tools.names();
    expect(withoutSchedules).toContain("create_agent");
    expect(withoutSchedules).not.toContain("create_schedule");
    expect(withoutSchedules).not.toContain("create_heartbeat");
    // Not from Paseo.
    for (const orchestration of [true, false, true]) {
      await context.client.patchDaemonConfig({ tools: { groups: { orchestration } } });
      const names = await tools.names();
      expect(names.includes("create_agent")).toBe(orchestration);
    }
  });

  test("agent tools resolve 7-char shortId returned by list_agents over HTTP MCP (#8556)", async () => {
    const context = await start();
    const user = await owner(context.daemon);
    const { id } = await agent(context, { title: "ShortId worker" });
    const { agents } = await user.use("list_agents", { cwd: context.daemon.workDir });
    expect((agents as Fields[]).map(({ agentId }) => agentId)).toEqual([id]);
    const agentId = id.slice(0, 7);
    expect((await user.use("get_agent_status", { agentId })).snapshot).toMatchObject({ id, title: "ShortId worker" });
    await user.use("send_agent_prompt", { agentId, prompt: "follow-up via shortId" });
    expect(await user.use("get_agent_activity", { agentId })).toMatchObject({ agentId: id });
    expect(await user.use("archive_agent", { agentId })).toEqual({ success: true });
  });

  test("live MCP archive/delete notifies subscribed queued callers and preserves reopen and silence controls", async () => {
    const context = await start();
    const { client, daemon } = context;
    const named = (title: string) => agent(context, { title });
    const [sender, gone] = [await named("Caller S"), await named("Archived caller")];
    const [idle, deleted, optOut, withdrawn, held, cascade] = [
      await named("Idle T"),
      await named("Delete T"),
      await named("OptOut T"),
      await named("Withdraw T"),
      await named("Held T"),
      await named("Cascade T"),
    ];
    const queue = async (tools: Tools, agentId: string, prompt: string) => {
      const sent = await tools.use("send_agent_prompt", { agentId, prompt, activeTurnBehavior: "queue" });
      return sent.messageId as string;
    };
    await client.sendAgentMessage(deleted.id, "Prior completed work");
    await client.waitForFinish(deleted.id, 10_000);
    for (const { id } of [deleted, optOut, withdrawn, held, cascade]) {
      await client.sendAgentMessage(id, `HOLD_CHILD ${id}`);
      await runs(context, id);
    }
    const made = await sender.tools.use("create_agent", { ...CHILD, title: "Child C", initialPrompt: "HOLD_CHILD" });
    const child = made.agentId as string;
    await runs(context, child);

    // None of these tells the sender anything.
    await queue(sender.tools, optOut.id, "SELF_ARCHIVE_MSG");
    await sender.tools.use("archive_agent", { agentId: optOut.id });
    const taken = await queue(sender.tools, withdrawn.id, "WITHDRAW_MSG");
    expect((await client.withdrawAgentQueueItem(withdrawn.id, taken)).withdrawn).toBe(true);
    const kept = await queue(sender.tools, held.id, "HELD_MSG");
    await client.cancelAgent(held.id);
    expect(await client.listAgentQueue(held.id)).toMatchObject({ held: true, items: [{ id: kept }] });
    await queue(gone.tools, cascade.id, "ARCHIVED_CALLER_MSG");
    await client.archiveAgent(gone.id);
    await client.archiveAgent(cascade.id);

    const early = await queue(sender.tools, idle.id, "IDLE_QUIET_MSG");
    await client.archiveAgent(idle.id);
    const first = await queue(sender.tools, child, "QUEUED_FOLLOW_UP_1");
    const second = await queue(sender.tools, child, "QUEUED_FOLLOW_UP_2");
    const last = await queue(sender.tools, deleted.id, "BUSY_DELETE_MSG");
    await client.archiveAgent(child);
    await client.deleteAgent(deleted.id);

    const expected = [
      [child, "Child C", first, "archived"],
      [child, "Child C", second, "archived"],
      [idle.id, "Idle T", early, "archived"],
      [deleted.id, "Delete T", last, "deleted"],
    ].map(
      ([id, title, message, how]) =>
        `Agent ${id} (${title}) was ${how} before your queued message (${message}) was delivered.`,
    );
    const heard = async () => {
      const texts = (await notices(context, sender.id, "agent_closed")).map(({ text }) => String(text));
      return texts.map((text) => text.split("\n\n")[0]).sort();
    };
    await expect.poll(heard, { timeout: 15_000 }).toEqual(expected.sort());

    await client.sendAgentMessage(child, "FRESH_REOPEN_WORK");
    const had = (text: string) => daemon.codex.prompts().some((prompt) => prompt.includes(text));
    await expect.poll(() => had("FRESH_REOPEN_WORK"), { timeout: 10_000 }).toBe(true);
    await client.waitForFinish(child, 10_000);
    expect([had("QUEUED_FOLLOW_UP_1"), had("IDLE_QUIET_MSG")]).toEqual([false, false]);
    expect(await heard()).toHaveLength(4);
  });

  test("restored queued subscription delivers closed notice when target is archived after daemon restart", async () => {
    const root = folder();
    const options = { paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
    let context = await start(options);
    const [sender, target] = [await agent(context, { title: "Caller S" }), await agent(context, { title: "Target" })];
    const agentId = target.id;
    await context.client.sendAgentMessage(agentId, "HOLD_CHILD before restart");
    await runs(context, agentId);
    const prompt = { agentId, prompt: "QUEUED_ACROSS_RESTART", activeTurnBehavior: "queue" };
    const { messageId: id } = await sender.tools.use("send_agent_prompt", prompt);
    await context.client.cancelAgent(agentId);
    expect((await context.client.listAgentQueue(agentId)).held).toBe(true);
    await cleanups.pop()!();

    context = await start(options);
    expect(await context.client.listAgentQueue(agentId)).toMatchObject({ held: true, items: [{ id }] });
    await context.client.archiveAgent(agentId);
    await expect.poll(() => notices(context, sender.id, "agent_closed"), { timeout: 15_000 }).toHaveLength(1);
    const [notice] = await notices(context, sender.id, "agent_closed");
    const lost = `Agent ${agentId} (Target) was archived before your queued message (${id}) was delivered.`;
    expect(notice?.text).toContain(lost);
  });

  test("persisted archivedQueueIds prevents stale idle and Stop-held replay after failed SQLite clear across restart while preserving post-archive sends and paseo.db recreation", async () => {
    const root = folder();
    const options = { paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
    let context = await start(options);
    const home = context.daemon.paseoHome;
    const named = (title: string) => agent(context, { title });
    const [sender, idle] = [await named("Caller S"), await named("Idle Archived T")];
    const [held, other] = [await named("Held Archived T"), await named("Other Active T")];
    const queue = async (tools: Tools, agentId: string, prompt: string) => {
      const sent = await tools.use("send_agent_prompt", { agentId, prompt, activeTurnBehavior: "queue" });
      return sent.messageId as string;
    };
    const had = (text: string) => context.daemon.codex.prompts().some((prompt) => prompt.includes(text));
    for (const { id } of [held, other]) {
      await context.client.sendAgentMessage(id, "HOLD_CHILD");
      await runs(context, id);
    }
    const failure = "block_archive_clear";
    changeDatabase(
      home,
      `CREATE TRIGGER ${failure} BEFORE DELETE ON agent_message_queue_items
       WHEN OLD.recipient_id IN ('${idle.id}', '${held.id}') BEGIN SELECT RAISE(ABORT, 'SQLITE_BUSY_TEST'); END`,
    );

    const staleIdle = await queue(sender.tools, idle.id, "STALE_PRE_IDLE");
    await context.client.archiveAgent(idle.id);
    const staleHeld = await queue(sender.tools, held.id, "STALE_PRE_HELD");
    await context.client.cancelAgent(held.id);
    await context.client.archiveAgent(held.id);
    const closed = async () => (await notices(context, sender.id, "agent_closed")).length;
    await expect.poll(closed, { timeout: 15_000 }).toBe(2);
    const dropped = (id: string) => readSavedAgent(home, id)?.archivedQueueIds;
    expect([dropped(idle.id), dropped(held.id)]).toEqual([[staleIdle], [staleHeld]]);

    const unrelated = await queue(sender.tools, other.id, "UNRELATED_ACTIVE_MSG");
    await context.client.cancelAgent(other.id);
    await queue(sender.tools, idle.id, "INTENTIONAL_POST_ARCHIVE");
    await cleanups.pop()!();
    changeDatabase(home, `DROP TRIGGER ${failure}`);

    context = await start(options);
    await expect.poll(() => had("INTENTIONAL_POST_ARCHIVE"), { timeout: 10_000 }).toBe(true);
    expect([had("STALE_PRE_IDLE"), had("STALE_PRE_HELD")]).toEqual([false, false]);
    expect([dropped(idle.id), dropped(held.id)]).toEqual([undefined, undefined]);
    await context.client.sendAgentMessage(held.id, "FRESH_REOPEN_AFTER_FAULT");
    await expect.poll(() => had("FRESH_REOPEN_AFTER_FAULT"), { timeout: 10_000 }).toBe(true);
    await context.client.waitForFinish(held.id, 10_000);
    expect(had("STALE_PRE_HELD")).toBe(false);
    expect(await context.client.listAgentQueue(other.id)).toMatchObject({ held: true, items: [{ id: unrelated }] });
    expect(await closed()).toBe(2);
    await cleanups.pop()!();

    // The numbers of messages begin again in a new database, so an old note must not hit a new message.
    for (const end of ["", "-wal", "-shm"]) rmSync(path.join(home, `paseo.db${end}`), { force: true });
    changeSavedAgent(home, held.id, { archivedQueueIds: [staleHeld] });
    context = await start(options);
    await context.client.sendAgentMessage(held.id, "HOLD_CHILD again");
    await runs(context, held.id);
    await queue(await owner(context.daemon, sender.id), held.id, "FRESH_AFTER_DB_RECREATE");
    await cleanups.pop()!();
    context = await start(options);
    await expect.poll(() => had("FRESH_AFTER_DB_RECREATE"), { timeout: 10_000 }).toBe(true);
    expect(had("STALE_PRE_HELD")).toBe(false);
  });

  // Not from Paseo. Paseo tests this without a daemon.
  test("messages for agents that are gone are dropped at the start, and their senders hear of it", async () => {
    const root = folder();
    const options = { paseoHomeRoot: path.join(root, "home"), workDir: path.join(root, "work") };
    let context = await start(options);
    const home = context.daemon.paseoHome;
    const [sender, away] = [await agent(context, { title: "Caller S" }), await agent(context, { title: "Away" })];
    await context.client.archiveAgent(away.id);
    await cleanups.pop()!();
    const deleted = "7b1b7b0c-3c64-4e0e-9d5a-0a4ad2b7a111";
    const source = JSON.stringify({ kind: "agent-message", agentId: sender.id, title: "Caller S" });
    for (const [id, bringsBack] of [[deleted, 1], [away.id, 0]] as const) {
      changeDatabase(home, "INSERT OR REPLACE INTO agent_message_queue_recipients VALUES (?, 9)", id);
      changeDatabase(
        home,
        `INSERT INTO agent_message_queue_items (recipient_id, id_json, seq, enqueued_at, text_json, attachments_json,
         unarchive, clear_pending_permissions, held, state, source_json)
         VALUES (?, '"left"', 8, '2026-12-01T10:00:00.000Z', '"LEFT_BEHIND"', '[]', ?, 0, 0, 'queued', ?)`,
        id,
        bringsBack,
        source,
      );
    }

    context = await start(options);
    const heard = async () => {
      const texts = (await notices(context, sender.id, "agent_closed")).map(({ text }) => String(text));
      return texts.map((text) => text.split("\n\n")[0]).sort();
    };
    const expected = [
      `Agent ${deleted} was deleted before your queued message (left) was delivered.`,
      `Agent ${away.id} (Away) was archived before your queued message (left) was delivered.`,
    ];
    await expect.poll(heard, { timeout: 15_000 }).toEqual(expected.sort());
    expect(context.daemon.codex.prompts().some((prompt) => prompt.includes("LEFT_BEHIND"))).toBe(false);
  });
});
