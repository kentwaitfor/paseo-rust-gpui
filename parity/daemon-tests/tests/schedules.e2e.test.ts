// Not from Paseo. Paseo's own tests of runs are in schedule-run-lifecycle.e2e.test.ts, and those of the commands in
// cli/31-schedule.e2e.test.ts.
import { mkdir, mkdtemp, readdir, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { DaemonClient } from "../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../support/daemon-test-context.ts";

type Draft = Parameters<DaemonClient["scheduleCreate"]>[0];

const YEARLY = { type: "cron", expression: "0 0 1 1 *", timezone: "UTC" } as const;
const CODEX = { provider: "codex", model: "gpt-5.4-mini", modeId: "full-access" };
const TIME = expect.stringMatching(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);

let home: string;
let ctx: DaemonTestContext;

const start = async () => {
  ctx = await createDaemonTestContext({ paseoHomeRoot: home, workDir: path.join(home, "work") });
};

beforeEach(async () => {
  home = await mkdtemp(path.join(os.tmpdir(), "schedules-"));
  await start();
});

afterEach(async () => {
  await ctx.cleanup();
  await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
});

async function create(draft: Partial<Draft> & Pick<Draft, "target">) {
  const made = await ctx.client.scheduleCreate({ prompt: "Look around", cadence: YEARLY, ...draft });
  return made.schedule!;
}

const agent = async (more: object = {}) =>
  (await ctx.client.createAgent({ ...CODEX, cwd: ctx.daemon.workDir, title: "Agent", ...more })).id;
const inspect = async (id: string) => (await ctx.client.scheduleInspect({ id })).schedule!;
const run = async (id: string) => (await ctx.client.scheduleRunOnce({ id })).schedule!;
const work = (id: string) => ctx.client.listAgentBackgroundWork(id);
const newAgent = (more: object = {}) =>
  ({ type: "new-agent", config: { ...CODEX, cwd: ctx.daemon.workDir, ...more } }) as const;

/** The conversation of an agent, without what differs between two runs. */
async function told(id: string) {
  const { entries } = await ctx.client.fetchAgentTimeline(id, { limit: 0 });
  return entries.map(({ item }) => item);
}

test("a heartbeat reaches its agent, and its run is saved", async () => {
  const agentId = await agent();
  const { id, ...summary } = await create({ name: " Daily ", target: { type: "agent", agentId } });
  expect(id).toMatch(/^[0-9a-f]{8}$/);
  expect(summary).toEqual({
    name: "Daily",
    prompt: "Look around",
    cadence: YEARLY,
    target: { type: "agent", agentId },
    status: "active",
    createdAt: TIME,
    updatedAt: TIME,
    nextRunAt: expect.stringMatching(/-01-01T00:00:00.000Z$/),
    lastRunAt: null,
    pausedAt: null,
    expiresAt: null,
    maxRuns: null,
  });

  const ran = await run(id);
  expect(ran.runs).toEqual([
    {
      id: expect.any(String),
      scheduledFor: TIME,
      startedAt: TIME,
      endedAt: TIME,
      status: "succeeded",
      agentId,
      output: expect.any(String),
      error: null,
    },
  ]);
  expect((await ctx.client.scheduleLogs({ id })).runs).toEqual(ran.runs);
  const folder = path.join(ctx.daemon.paseoHome, "schedules");
  expect(await readdir(folder)).toEqual([`${id}.json`]);
  const file = await readFile(path.join(folder, `${id}.json`), "utf8");
  expect(file).toBe(JSON.stringify(await inspect(id), null, 2));

  const fired = `Schedule "Daily" fired (id=${id}, run=${ran.runs[0]!.id}).\nLook around`;
  const prompt = ctx.daemon.codex.prompts().at(-1);
  expect(prompt).toContain(fired);
  const [message, answer] = await told(agentId);
  expect(message).toMatchObject({
    type: "tool_call",
    name: "heartbeat",
    status: "completed",
    detail: { type: "plain_text", text: fired, icon: "sparkles" },
  });
  expect(answer).toMatchObject({ type: "assistant_message", text: ran.runs[0]!.output });
});

test("only a message of the user counts as one, so a heartbeat does not move its workspace up", async () => {
  const { client, daemon } = ctx;
  const open = async (name: string) => {
    const folder = path.join(daemon.workDir, name);
    await mkdir(folder);
    return (await client.openProject(folder)).workspace!.id;
  };
  const older = await open("older");
  const agentId = await agent({ workspaceId: older, cwd: path.join(daemon.workDir, "older"), initialPrompt: "Say hello" });
  await client.waitForFinish(agentId, 10_000);
  const newer = await open("newer");
  const asked = async () => (await client.fetchAgent(agentId))?.agent.lastUserMessageAt;
  const before = await asked();
  expect(before).toEqual(TIME);

  const { id } = await create({ target: { type: "agent", agentId } });
  await run(id);
  expect(await asked()).toBe(before);
  const listed = await client.fetchWorkspaces({ sort: [{ key: "activity_at", direction: "desc" }] });
  expect(listed.entries.map((workspace) => workspace.id)).toEqual([newer, older]);

  await client.sendMessage(agentId, "Say hello again");
  await client.waitForFinish(agentId, 10_000);
  expect(await asked()).not.toBe(before);
});

test("an agent shows its heartbeats, and the user can stop them", async () => {
  const agentId = await agent();
  const target = { type: "agent", agentId } as const;
  const first = await create({ name: "First", target });
  const second = await create({ target });
  const all = await work(agentId);
  expect(all).toEqual([
    {
      id: `heartbeat:${first.id}`,
      kind: "heartbeat",
      description: "First",
      startedAt: first.createdAt,
      canStop: true,
      stopToken: expect.any(String),
    },
    {
      id: `heartbeat:${second.id}`,
      kind: "heartbeat",
      description: null,
      startedAt: second.createdAt,
      canStop: true,
      stopToken: expect.any(String),
    },
  ]);
  const shown = (await ctx.client.fetchAgent({ agentId }))!.agent;
  expect(shown).toMatchObject({ backgroundWork: { count: 2, runningCount: 0, heartbeatCount: 2 }, waitingOn: 0 });

  await ctx.client.scheduleRunOnce({ id: first.id });
  expect((await work(agentId))[0]).toEqual(all[0]);
  await ctx.client.schedulePause({ id: first.id });
  expect(await work(agentId)).toEqual([all[1]]);
  await ctx.client.scheduleResume({ id: first.id });
  const resumed = (await work(agentId)).find((item) => item.id === all[0]!.id)!;
  expect(resumed.stopToken).not.toBe(all[0]!.stopToken);
  await expect(ctx.client.stopAgentBackgroundWork(agentId, all[0]!)).rejects.toThrow(
    "Background work is no longer available to stop",
  );
  await ctx.client.stopAgentBackgroundWork(agentId, resumed);
  expect((await ctx.client.scheduleList()).schedules.map(({ id }) => id)).toEqual([second.id]);

  await ctx.client.archiveAgent(agentId);
  await expect.poll(async () => (await inspect(second.id)).status).toBe("completed");
  expect(await inspect(second.id)).toMatchObject({ nextRunAt: null, runs: [] });
});

test("a run says why it failed", async () => {
  const last = async (id: string) => {
    const { status, runs } = await run(id);
    const { error, output, agentId } = runs.at(-1)!;
    return { status, run: runs.at(-1)!.status, error, output, hasAgent: agentId !== null };
  };
  const gone = "00000000-0000-4000-8000-000000000001";
  const lost = await create({ target: { type: "agent", agentId: gone } });
  expect(await last(lost.id)).toEqual({
    status: "completed",
    run: "failed",
    error: `Agent ${gone} no longer exists`,
    output: null,
    hasAgent: false,
  });
  const cwd = path.join(home, "missing");
  const away = await create({ target: newAgent({ cwd }) });
  expect(await last(away.id)).toMatchObject({
    status: "completed",
    error: `Working directory ${cwd} no longer exists`,
  });

  const failing = await create({ prompt: "Emit a turn failure.", target: newAgent() });
  expect(await last(failing.id)).toEqual({
    status: "active",
    run: "failed",
    error: "Requested stand-in failure",
    output: null,
    hasAgent: true,
  });
  const mode = await create({ target: newAgent({ modeId: "no-such-mode" }) });
  expect(await last(mode.id)).toEqual({
    status: "active",
    run: "failed",
    error: "Invalid mode 'no-such-mode' for provider 'codex'. Available modes: auto, auto-review, full-access",
    output: null,
    hasAgent: false,
  });

  const busy = await agent();
  await ctx.client.sendMessage(busy, "HOLD_CHILD");
  await expect.poll(async () => (await ctx.client.fetchAgent({ agentId: busy }))!.agent.status).toBe("running");
  const heartbeat = await create({ target: { type: "agent", agentId: busy } });
  expect(await last(heartbeat.id)).toMatchObject({
    status: "active",
    error: `Agent ${busy} already has an active run`,
  });
}, 60_000);

test("the agent of a run has what the schedule says", async () => {
  const target = newAgent({
    modeId: undefined,
    archiveOnFinish: false,
    systemPrompt: "Be brief",
    featureValues: { fast_mode: true, plan_mode: true },
    providerOptions: { plan_mode: false },
  });
  const { id } = await create({ prompt: "First line\nSecond line", target });
  const ran = await run(id);
  const [only] = ran.runs;
  const { agent: made } = (await ctx.client.fetchAgent({ agentId: only!.agentId! }))!;
  expect(made.labels).toEqual({ "paseo.schedule-id": id, "paseo.schedule-run": only!.id });
  // Nobody is there to answer, so the agent asks nobody.
  expect(made).toMatchObject({ title: "First line", currentModeId: "full-access", model: CODEX.model });
  expect(only!.workspaceId).toBe(made.workspaceId);
  expect(only!.output).toBe("Hello world");
  expect((await told(made.id)).map((item) => item.type)).toEqual(["user_message", "assistant_message"]);
  const { entries } = await ctx.client.fetchWorkspaces();
  expect(entries.find((one) => one.id === made.workspaceId)?.title).toBe("First line");
});

test("an agent that says nothing is told about by what it did", async () => {
  const { id } = await create({ prompt: "Work without replying", target: newAgent() });
  const ran = await run(id);
  expect(ran.runs[0]).toMatchObject({ status: "succeeded" });
  expect(ran.runs[0]!.output).toBe("[User] Work without replying");
});

test("a request that cannot be done says why", async () => {
  const { id } = await create({ target: newAgent() });
  /** The error, or `null` if there is none. */
  const why = async (asked: Promise<{ error: string | null }>) => {
    try {
      return (await asked).error;
    } catch (error) {
      expect(error).toMatchObject({ code: "schedule_request_failed" });
      return (error as Error).message.split(" requestType=")[0];
    }
  };
  const { client } = ctx;
  const heartbeat = await create({ target: { type: "agent", agentId: await agent() } });
  expect([
    await why(client.scheduleInspect({ id: "0000beef" })),
    await why(client.scheduleInspect({ id: "../secret" })),
    await why(client.scheduleRunOnce({ id: "0000beef" })),
    await why(client.scheduleDelete({ id: "0000beef" })),
    await why(client.scheduleResume({ id })),
    await why(client.scheduleUpdate({ id, prompt: "  " })),
    await why(client.scheduleUpdate({ id: heartbeat.id, newAgentConfig: { model: "gpt-5" } })),
    await why(client.scheduleCreate({ prompt: "A", target: newAgent(), cadence: { type: "cron", expression: "* *" } })),
    await why(
      client.scheduleCreate({ prompt: "A", target: newAgent(), cadence: { ...YEARLY, timezone: "Not/AZone" } }),
    ),
  ]).toEqual([
    "Schedule not found: 0000beef",
    'Invalid schedule id: "../secret"',
    "Schedule not found: 0000beef",
    null,
    null,
    "Schedule prompt is required",
    "new-agent config updates are only valid for new-agent target schedules",
    "Cron expressions must have 5 fields",
    "Invalid cron time zone: Not/AZone",
  ]);
});

test("schedules go on after a crash, but not the run that it interrupted", async () => {
  const agentId = await agent();
  const heartbeat = await create({ name: "Beat", target: { type: "agent", agentId } });
  const [before] = await work(agentId);
  const { id } = await create({ prompt: "HOLD_CHILD", target: newAgent() });
  void ctx.client.scheduleRunOnce({ id }).catch(() => {});
  await expect.poll(async () => (await inspect(id)).runs[0]?.agentId ?? null).not.toBeNull();
  const [running] = (await inspect(id)).runs;
  expect(running).toMatchObject({ status: "running", endedAt: null });
  await ctx.client.close();
  await ctx.daemon.kill();

  await start();
  const { runs, status } = await inspect(id);
  expect(status).toBe("active");
  expect({ ...runs[0], id: undefined }).toMatchObject({
    status: "failed",
    endedAt: TIME,
    agentId: running!.agentId,
    workspaceId: running!.workspaceId,
  });
  expect(runs[0]!.error).toBe("Daemon restarted before the scheduled run completed");
  await expect
    .poll(async () => (await ctx.client.fetchWorkspaces()).entries.map((one) => one.id))
    .not.toContain(running!.workspaceId);
  const [after] = await work(agentId);
  expect(after).toEqual({ ...before, stopToken: expect.any(String) });
  expect(after!.id).toBe(`heartbeat:${heartbeat.id}`);
}, 60_000);
