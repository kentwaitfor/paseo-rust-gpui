// Not from Paseo. Checks how a plan of Codex gets to the user, and what the user's answer does.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { owner } from "../../../support/agent-tools.ts";
import { isRunning } from "../../../support/codex-stand-in.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let home: string;

beforeEach(async () => {
  home = mkdtempSync(path.join(tmpdir(), "codex-plans-"));
  ctx = await createDaemonTestContext({ paseoHomeRoot: home });
  ctx.daemon.codex.offerPlans();
});

afterEach(async () => {
  await ctx.cleanup();
  rmSync(home, { recursive: true, force: true });
}, 60_000);

const makePlanner = (plans = true) =>
  ctx.client.createAgent({
    provider: "codex",
    cwd: ctx.daemon.workDir,
    modeId: "full-access",
    title: "Plans",
    providerOptions: { plan_mode: plans },
  });

/** Sends a message and returns what the agent wants to know after it. */
async function ask(agentId: string, text: string) {
  await ctx.client.sendMessage(agentId, text);
  const state = await ctx.client.waitForFinish(agentId, 30_000);
  const requests = state.final?.pendingPermissions ?? [];
  expect(state.status).toBe(requests.length > 0 ? "permission" : "idle");
  return requests;
}

async function rows(agentId: string): Promise<Record<string, unknown>[]> {
  const { entries } = await ctx.client.fetchAgentTimeline(agentId, { limit: 0 });
  return entries.map(({ item }) => item as unknown as Record<string, unknown>);
}

/** The rows about plans that the user was asked about. */
const plans = async (agentId: string) => (await rows(agentId)).filter(({ name }) => name === "plan_approval");

const row = (id: string | undefined, text: string, status: string, metadata?: object) => ({
  type: "tool_call",
  callId: id,
  name: "plan_approval",
  status,
  error: null,
  detail: { type: "plan", text },
  ...(metadata && { metadata }),
});

async function plansNow(agentId: string): Promise<unknown> {
  const features = (await ctx.client.fetchAgent(agentId))?.agent.features ?? [];
  return features.find(({ id }) => id === "plan_mode")?.value;
}

const ORDER = `The user approved the plan. Implement it now. Do not restate or revise the plan unless blocked.

Approved plan:

# Plan

Use /docs

Carry out the work, make the necessary code changes, and verify the result.`;

describe("a plan of Codex", () => {
  test("the work begins once the user agrees", async () => {
    const { id } = await makePlanner();
    const [request, ...others] = await ask(id, "PROPOSE # Plan  \n\nUse /docs ");
    expect(others).toEqual([]);
    const text = "# Plan\n\nUse /docs";
    expect(request).toEqual({
      id: expect.stringMatching(/^permission-/),
      provider: "codex",
      name: "CodexPlanApproval",
      kind: "plan",
      title: "Plan",
      description: "Review the proposed plan before implementation starts.",
      input: { plan: text },
      actions: [
        { id: "dismiss", label: "Dismiss", behavior: "deny", variant: "danger", intent: "dismiss" },
        { id: "implement", label: "Implement", behavior: "allow", variant: "primary", intent: "implement" },
      ],
      metadata: { planText: text, source: "codex_plan_approval" },
    });
    expect(await plans(id)).toEqual([row(request?.id, text, "running")]);
    expect((await rows(id)).filter(({ name }) => name === "plan")).toEqual([]);

    ctx.daemon.codex.offerSkills([{ name: "docs", path: "/top/docs" }]);
    const answer = { behavior: "allow" as const, selectedActionId: "implement" };
    await ctx.client.respondToPermissionAndWait(id, request!.id, answer, 15_000);
    expect((await ctx.client.waitForFinish(id, 30_000)).status).toBe("idle");
    expect(await plans(id)).toEqual([row(request?.id, text, "completed", { approved: true })]);
    const said = (await rows(id)).filter(({ type }) => type === "user_message");
    expect(said.at(-1)).toMatchObject({ text: ORDER });
    expect(await plansNow(id)).toBe(false);

    const [, work] = ctx.daemon.codex.requests("turn/start").filter(({ params }) => params.collaborationMode);
    expect(work?.params).toMatchObject({
      // The plan names a skill, but the user did not.
      input: [{ type: "text", text: ORDER, text_elements: [] }],
      collaborationMode: { mode: "default" },
    });
  }, 60_000);

  test("the tools for agents can agree too", async () => {
    const { id } = await makePlanner();
    const [request] = await ask(id, "PLAN one | ## Two | 3. three");
    expect(request?.input).toEqual({ plan: "- one\n## Two\n3. three" });
    const tools = await owner(ctx.daemon);
    const response = { behavior: "allow" };
    await tools.use("respond_to_permission", { agentId: id, requestId: request!.id, response });
    await expect.poll(() => ctx.daemon.codex.prompts().join("\n")).toContain("The user approved the plan.");
    expect((await ctx.client.waitForFinish(id, 30_000)).status).toBe("idle");
  }, 60_000);

  test("without a yes the agent goes on planning", async () => {
    const { id } = await makePlanner();
    const [first] = await ask(id, "PROPOSE first");
    const no = { behavior: "deny" as const, message: "Not like that" };
    await ctx.client.respondToPermissionAndWait(id, first!.id, no, 15_000);
    expect((await ctx.client.fetchAgent(id))?.agent.pendingPermissions).toEqual([]);

    // A message instead of an answer is a no as well.
    const [second] = await ask(id, "PROPOSE second");
    const [third, ...others] = await ask(id, "PROPOSE third");
    expect(others).toEqual([]);
    expect(await plans(id)).toEqual([
      row(first?.id, "first", "completed", { approved: false }),
      row(second?.id, "second", "completed", { approved: false }),
      row(third?.id, "third", "running"),
    ]);
    expect(await plansNow(id)).toBe(true);
  }, 60_000);

  test("nobody is asked after a stopped turn or outside of planning", async () => {
    const { id } = await makePlanner();
    await ctx.client.sendMessage(id, "HOLD_CHILD\nPLAN one");
    await expect.poll(() => ctx.daemon.codex.prompts().join("\n")).toContain("HOLD_CHILD");
    await ctx.client.cancelAgent(id);
    expect((await ctx.client.waitForFinish(id, 30_000)).final?.pendingPermissions).toEqual([]);
    expect(await plans(id)).toEqual([]);

    const worker = await makePlanner(false);
    expect(await ask(worker.id, "PROPOSE later ")).toEqual([]);
    expect(await ask(worker.id, "PLAN one")).toEqual([]);
    const shown = (await rows(worker.id)).filter(({ type }) => type === "tool_call" || type === "todo");
    expect(shown).toMatchObject([
      { name: "plan", status: "completed", detail: { type: "plan", text: "later" } },
      { type: "todo", items: [{ text: "one", status: "pending" }] },
    ]);
  }, 60_000);

  test("a plan waits longer than the program that made it", async () => {
    const { id } = await makePlanner();
    const end = async () => {
      const { pid } = ctx.daemon.codex.requests("turn/start").at(-1)!;
      process.kill(pid, "SIGKILL");
      await expect.poll(() => isRunning(pid)).toBe(false);
      // The daemon needs a moment to notice.
      await new Promise((resolve) => setTimeout(resolve, 500));
    };
    const [first] = await ask(id, "PROPOSE first");
    await end();
    expect((await ctx.client.fetchAgent(id))?.agent).toMatchObject({ status: "idle", pendingPermissions: [first] });
    expect(await plans(id)).toEqual([row(first?.id, "first", "running")]);
    const [second, ...others] = await ask(id, "PROPOSE second");
    expect(others).toEqual([]);

    await end();
    await ctx.client.respondToPermissionAndWait(id, second!.id, { behavior: "allow" }, 15_000);
    expect((await ctx.client.waitForFinish(id, 30_000)).status).toBe("idle");
    expect(ctx.daemon.codex.prompts().at(-1)).toContain("Approved plan:\n\nsecond\n");
    expect(await plansNow(id)).toBe(false);

    await ctx.client.setAgentFeature(id, "plan_mode", true);
    const [third] = await ask(id, "PROPOSE third");
    await end();
    await ctx.client.respondToPermissionAndWait(id, third!.id, { behavior: "deny" }, 15_000);
    expect((await ctx.client.fetchAgent(id))?.agent.pendingPermissions).toEqual([]);

    const [fourth] = await ask(id, "PROPOSE fourth");
    await end();
    await ctx.client.archiveAgent(id);
    expect(await plans(id)).toEqual([
      row(first?.id, "first", "completed", { approved: false }),
      row(second?.id, "second", "completed", { approved: true }),
      row(third?.id, "third", "completed", { approved: false }),
      row(fourth?.id, "fourth", "canceled", {}),
    ]);
  }, 60_000);

  test("a plan does not wait after a restart", async () => {
    const { id } = await makePlanner();
    const [request] = await ask(id, "PROPOSE first");
    await ctx.cleanup();
    ctx = await createDaemonTestContext({ paseoHomeRoot: home });
    expect(await plans(id)).toEqual([row(request?.id, "first", "canceled", {})]);
    expect((await ctx.client.fetchAgent(id))?.agent.pendingPermissions).toEqual([]);
  }, 60_000);
});
