// The first part is from Paseo 0.22.4, packages/server/src/server/agent/mcp-parity.e2e.test.ts. Only the setup was
// changed: the daemon is a program here, and its agents use the stand-in for Codex. The rest is not from Paseo.
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { type Fields, owner, type Tools } from "../../support/agent-tools.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const NEW_YEAR = { prompt: " Look around ", cron: "0 0 1 1 *" };
const TIME = expect.stringMatching(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);

let ctx: DaemonTestContext;
let user: Tools;
let agent: Tools;
let agentId: string;

const str = (value: unknown) => {
  expect(value).toBeTypeOf("string");
  return value as string;
};
const list = (value: unknown) => value as Fields[];
const cwd = () => ctx.daemon.workDir;

async function another(more: object = {}): Promise<{ id: string; tools: Tools }> {
  const { id } = await ctx.client.createAgent({ provider: "codex", cwd: cwd(), title: "Agent", ...more });
  return { id, tools: await owner(ctx.daemon, id) };
}

beforeAll(async () => {
  ctx = await createDaemonTestContext();
  user = await owner(ctx.daemon);
  ({ id: agentId, tools: agent } = await another());
});

afterAll(() => ctx.cleanup());

async function deleteScheduleIfPresent(id: string | null): Promise<void> {
  if (id) await user.call("delete_schedule", { id });
}

/** Why a tool did not do what it was asked. */
async function why(tools: Tools, name: string, args: Fields): Promise<string> {
  const { isError, content } = await tools.call(name, args);
  expect(isError, JSON.stringify(content)).toBe(true);
  return content[0]!.text.replace(/^Input validation error: Invalid arguments for tool \w+: /, "Arguments: ");
}

describe("Suite C: Schedule Tools", () => {
  test("create_schedule and list_schedules", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await user.use("create_schedule", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity schedule list",
        provider: "claude",
      });
      scheduleId = str(created.id);

      const listed = await user.use("list_schedules");
      const schedules = list(listed.schedules);
      expect(schedules).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            id: scheduleId,
            name: "Parity schedule list",
          }),
        ]),
      );
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("create_schedule accepts provider/model syntax", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await user.use("create_schedule", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity provider schedule",
        provider: "codex/gpt-5.4",
      });
      scheduleId = str(created.id);
      expect(created.target).toMatchObject({
        type: "new-agent",
        config: {
          provider: "codex",
          model: "gpt-5.4",
        },
      });
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("create_schedule and update_schedule set archive on finish", async () => {
    let scheduleId: string | null = null;
    try {
      const createArgs = {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity archive on finish schedule",
        provider: "claude",
      };
      const created = await user.use("create_schedule", createArgs);
      scheduleId = str(created.id);
      expect(created.target).toMatchObject({ type: "new-agent", config: {} });
      expect(created.target).not.toHaveProperty("config.archiveOnFinish");

      const recreated = await user.use("create_schedule", {
        ...createArgs,
        archiveOnFinish: false,
      });
      expect(recreated.id).toBe(scheduleId);
      expect(recreated.target).toMatchObject({ config: { archiveOnFinish: false } });

      for (const archiveOnFinish of [true, false]) {
        const updated = await user.use("update_schedule", {
          id: scheduleId,
          archiveOnFinish,
        });
        expect(updated.target).toMatchObject({ config: { archiveOnFinish } });
      }

      const listed = await user.use("list_schedules", {});
      const named = list(listed.schedules).filter(
        (schedule) => schedule.name === createArgs.name,
      );
      expect(named).toHaveLength(1);
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("inspect_schedule returns details", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await user.use("create_schedule", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity inspect schedule",
        provider: "claude",
      });
      scheduleId = str(created.id);

      const inspected = await user.use("inspect_schedule", {
        id: scheduleId,
      });
      expect(inspected).toMatchObject({
        id: scheduleId,
        name: "Parity inspect schedule",
        prompt: "say hello",
        status: "active",
      });
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("pause and resume schedule", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await user.use("create_schedule", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity pause schedule",
        provider: "claude",
      });
      scheduleId = str(created.id);

      await user.use("pause_schedule", { id: scheduleId });
      const paused = await user.use("inspect_schedule", {
        id: scheduleId,
      });
      expect(paused.status).toBe("paused");

      await user.use("resume_schedule", { id: scheduleId });
      const resumed = await user.use("inspect_schedule", {
        id: scheduleId,
      });
      expect(resumed.status).toBe("active");
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("delete_schedule removes schedule", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await user.use("create_schedule", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity delete schedule",
        provider: "claude",
      });
      scheduleId = str(created.id);

      await user.use("delete_schedule", { id: scheduleId });
      scheduleId = null;

      const listed = await user.use("list_schedules");
      const schedules = list(listed.schedules);
      expect(schedules.some((schedule) => schedule.id === created.id)).toBe(false);
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("create_heartbeat targets the scoped agent", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await agent.use("create_heartbeat", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        name: "Parity heartbeat",
      });
      scheduleId = str(created.id);
      expect(created.target).toMatchObject({
        type: "agent",
        agentId: agentId,
      });
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("create_schedule on agent MCP accepts provider/model override for new-agent", async () => {
    let scheduleId: string | null = null;
    try {
      const created = await agent.use("create_schedule", {
        prompt: "say hello",
        cron: "*/5 * * * *",
        provider: "codex/gpt-5.4",
      });
      scheduleId = str(created.id);
      expect(created.target).toMatchObject({
        type: "new-agent",
        config: {
          provider: "codex",
          model: "gpt-5.4",
        },
      });
    } finally {
      await deleteScheduleIfPresent(scheduleId);
    }
  });

  test("create_heartbeat is omitted without callerAgentId", async () => {
    expect(await user.names()).not.toContain("create_heartbeat");
    const args = { prompt: "say hello", cron: "*/5 * * * *" };
    const response = await user.ask("tools/call", { name: "create_heartbeat", arguments: args });
    expect(await response.text()).toMatch(/create_heartbeat not found/);
  });
});

describe("what an agent's schedules are like", () => {
  test("new agents are like the one that made the schedule", async () => {
    const servers = { files: { type: "http", url: "http://127.0.0.1:9/files" } };
    const { tools } = await another({
      model: "gpt-5.4-mini",
      thinkingOptionId: "low",
      modeId: "full-access",
      systemPrompt: "Be brief",
      mcpServers: servers,
    });
    const config = async (more: Fields) => {
      const made = await tools.use("create_schedule", { ...NEW_YEAR, ...more });
      await deleteScheduleIfPresent(str(made.id));
      const { type, config } = made.target as { type: string; config: Fields };
      expect(type).toBe("new-agent");
      const { providerOptions: _, ...rest } = config;
      return rest;
    };
    const common = { thinkingOptionId: "low", systemPrompt: "Be brief", mcpServers: servers };
    const own = { ...common, provider: "codex", modeId: "full-access", cwd: cwd() };
    expect(await config({})).toEqual({ ...own, model: "gpt-5.4-mini" });
    // A provider without a model starts with its usual one.
    expect(await config({ provider: "codex", cwd: "sub/../other", isolation: "worktree" })).toEqual({
      ...own,
      cwd: path.join(cwd(), "other"),
      isolation: "worktree",
    });
    expect(await config({ provider: "claude/opus", cwd: "~/x", archiveOnFinish: false })).toEqual({
      ...common,
      provider: "claude",
      model: "opus",
      cwd: path.join(ctx.daemon.userHome, "x"),
      archiveOnFinish: false,
    });
    expect(await why(tools, "create_schedule", { ...NEW_YEAR, provider: "codex/" })).toBe(
      "provider must be <provider> or <provider>/<model>",
    );
  });

  test("a schedule with the same name and target gets new values", async () => {
    const first = await agent.use("create_schedule", { ...NEW_YEAR, name: " Yearly ", timezone: "Asia/Tokyo" });
    const id = str(first.id);
    expect(first).toEqual({
      id,
      name: "Yearly",
      prompt: "Look around",
      cadence: { type: "cron", expression: "0 0 1 1 *", timezone: "Asia/Tokyo" },
      target: { type: "new-agent", config: expect.objectContaining({ provider: "codex", cwd: cwd() }) },
      status: "active",
      createdAt: TIME,
      updatedAt: TIME,
      nextRunAt: expect.stringMatching(/-12-31T15:00:00.000Z$/),
      lastRunAt: null,
      pausedAt: null,
      expiresAt: null,
      maxRuns: null,
    });
    await agent.use("pause_schedule", { id });
    const again = await agent.use("create_schedule", {
      prompt: "Again",
      cron: "0 12 1 1 *",
      name: "Yearly",
      maxRuns: 3,
      expiresIn: "2h30m",
    });
    const lasts = Date.parse(str(again.expiresAt)) - Date.parse(str(again.updatedAt));
    expect(Math.abs(lasts - 9_000_000)).toBeLessThan(5_000);
    expect(again).toEqual({
      ...first,
      prompt: "Again",
      cadence: { type: "cron", expression: "0 12 1 1 *", timezone: "Asia/Tokyo" },
      nextRunAt: expect.stringMatching(/-01-01T03:00:00.000Z$/),
      updatedAt: TIME,
      expiresAt: TIME,
      maxRuns: 3,
    });
    const elsewhere = await agent.use("create_schedule", { ...NEW_YEAR, name: "Yearly", cwd: "other" });
    expect(elsewhere.id).not.toBe(id);
    await deleteScheduleIfPresent(id);
    await deleteScheduleIfPresent(str(elsewhere.id));
  });

  test("a schedule runs when an agent asks for it", async () => {
    await mkdir(path.join(cwd(), "place"));
    const args = { ...NEW_YEAR, cwd: path.join(cwd(), "place"), provider: "codex/gpt-5.4-mini" };
    const id = str((await user.use("create_schedule", args)).id);
    const ran = await agent.use("run_schedule_once", { id });
    expect(ran.runs).toMatchObject([{ status: "succeeded", output: "Hello world", error: null }]);
    expect(await agent.use("schedule_logs", { id })).toEqual({ runs: ran.runs });
    expect(await agent.use("inspect_schedule", { id })).toEqual(ran);
    const { runs: _, ...summary } = ran;
    expect((await agent.use("list_schedules")).schedules).toEqual([summary]);
    expect(await user.use("delete_schedule", { id })).toEqual({ success: true });
    expect(await why(user, "inspect_schedule", { id })).toBe(`Schedule not found: ${id}`);
  });

  test("a change says what it changes", async () => {
    const id = str((await agent.use("create_schedule", { ...NEW_YEAR, name: "Changing" })).id);
    const change = async (more: Fields) => {
      const { name, prompt, cadence, target, maxRuns, expiresAt } = await agent.use("update_schedule", { id, ...more });
      const { provider, model, modeId, cwd } = (target as { config: Fields }).config;
      return { name, prompt, cadence, maxRuns, expiresAt, provider, model, modeId, cwd };
    };
    const usual = await change({});
    const cron = (expression: string, zone: object = {}) => ({ cadence: { type: "cron", expression, ...zone } });
    const tokyo = { timezone: "Asia/Tokyo" };
    let now = usual;
    for (const [more, changed] of [
      [{ cron: " 0 9 * * * ", timezone: " Asia/Tokyo " }, cron("0 9 * * *", tokyo)],
      [{ cron: "0 10 * * *" }, cron("0 10 * * *", tokyo)],
      [{ cron: " " }, {}],
      [{ every: "3h" }, cron("0 */3 * * *", tokyo)],
      [{ name: " New ", prompt: " Other ", maxRuns: 5 }, { name: "New", prompt: "Other", maxRuns: 5 }],
      [{ name: null, maxRuns: null }, { name: null, maxRuns: null }],
      [{ provider: "claude" }, { provider: "claude" }],
      [{ provider: "codex/a", mode: "auto" }, { provider: "codex", model: "a", modeId: "auto" }],
      [{ model: null, mode: null }, { model: undefined, modeId: undefined }],
      [{ cwd: "sub" }, { cwd: path.join(cwd(), "sub") }],
      [{ expiresIn: "1h" }, { expiresAt: TIME }],
      [{ clearExpires: true, unknown: 1 }, { expiresAt: null }],
    ] as [Fields, Fields][]) {
      now = { ...now, ...changed } as typeof now;
      expect(await change(more), JSON.stringify(more)).toEqual(now);
    }
    for (const [more, said] of [
      [{ timezone: "UTC" }, "timezone can only be used with cron"],
      [{ every: "7m" }, "7m cannot be represented faithfully by five-field cron"],
      [{ every: "5m", cron: "0 0 * * *" }, "Specify at most one of every or cron"],
      [{ expiresIn: "1h", clearExpires: true }, "Specify at most one of expiresIn or clearExpires"],
      [{ provider: "codex/a", model: "b" }, "Conflicting model values provided"],
      [{ provider: "codex/a", model: null }, "provider specifies a model but model is null"],
      [{ prompt: " " }, "Arguments: prompt: Too small: expected string to have >=1 characters"],
    ] as [Fields, string][]) {
      expect(await why(agent, "update_schedule", { id, ...more }), JSON.stringify(more)).toBe(said);
    }
    await deleteScheduleIfPresent(id);
  });

  test("a time that never comes is a mistake", async () => {
    for (const [more, said] of [
      [{ cron: "* *", prompt: " " }, "prompt: prompt is required, cron: Cron expressions must have 5 fields"],
      [{ cron: "0 0 30 2 *" }, "cron: Unable to compute next run time for cron expression: 0 0 30 2 *"],
      [{ timezone: "No/Where" }, "timezone: Invalid cron time zone: No/Where"],
      [{ cron: "x", maxRuns: 1.5 }, "maxRuns: Invalid input: expected int, received number"],
      [{ expiresIn: "1d" }, "expiresIn: Invalid duration format: 1d. Use formats like: 5m, 30s, 1h, 2h30m"],
    ] as [Fields, string][]) {
      const args = { ...NEW_YEAR, provider: "codex", ...more };
      expect(await why(user, "create_schedule", args)).toBe(`Arguments: ${said}`);
    }
    const late = { ...NEW_YEAR, provider: "codex", expiresIn: "9999999999h" };
    expect(await why(user, "create_schedule", late)).toBe("Invalid time value");
    expect(await why(user, "create_schedule", { ...NEW_YEAR, provider: " " })).toBe(
      "provider is required when target is new-agent",
    );
    expect((await user.use("list_schedules")).schedules).toEqual([]);
  });

  test("a heartbeat belongs to its agent", async () => {
    const own = await another();
    const heartbeat = str((await own.tools.use("create_heartbeat", { ...NEW_YEAR, name: "Beat" })).id);
    const work = await ctx.client.listAgentBackgroundWork(own.id);
    expect(work).toMatchObject([{ id: `heartbeat:${heartbeat}`, kind: "heartbeat", description: "Beat" }]);
    const again = await own.tools.use("create_heartbeat", { prompt: "New", cron: "0 0 1 2 *", name: "Beat" });
    expect(again).toMatchObject({ id: heartbeat, prompt: "New" });

    const { id, tools } = await another();
    expect(await why(tools, "delete_heartbeat", { id: heartbeat })).toBe(
      `Heartbeat ${heartbeat} does not belong to caller ${id}`,
    );
    expect((await user.use("list_schedules")).schedules).toEqual([]);
    for (const name of ["inspect_schedule", "pause_schedule", "delete_schedule", "run_schedule_once"]) {
      expect(await why(own.tools, name, { id: heartbeat })).toBe(`Schedule not found: ${heartbeat}`);
    }
    const schedule = str((await own.tools.use("create_schedule", NEW_YEAR)).id);
    expect(await why(own.tools, "delete_heartbeat", { id: schedule })).toBe(`Heartbeat not found: ${schedule}`);
    expect(await why(own.tools, "delete_heartbeat", { id: "../x" })).toBe('Invalid schedule id: "../x"');
    await deleteScheduleIfPresent(schedule);
    expect(await own.tools.use("delete_heartbeat", { id: heartbeat })).toEqual({ success: true });
    // The provider never said what runs, so nothing is known now.
    await expect(ctx.client.listAgentBackgroundWork(own.id)).rejects.toThrow("Background work inventory is unavailable");
  });

  test("the user can turn the tools for schedules off", async () => {
    await ctx.client.patchDaemonConfig({ tools: { groups: { schedules: false } } });
    const names = await Promise.all([agent.names(), user.names()]);
    await ctx.client.patchDaemonConfig({ tools: { groups: { schedules: true } } });
    for (const all of names) {
      expect(all).toContain("create_agent");
      expect(all.filter((name) => /schedule|heartbeat/.test(name))).toEqual([]);
    }
  });
});
