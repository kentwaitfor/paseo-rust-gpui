// Not from Paseo: 0.22.4 checks this inside of its Codex provider only, in codex-app-server-agent.test.ts.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(async () => {
  await ctx.cleanup();
}, 60_000);

const create = (outputSchema: Record<string, unknown>) =>
  ctx.client.createAgent({
    provider: "codex",
    cwd: ctx.daemon.workDir,
    title: "Form",
    initialPrompt: "Say hello",
    outputSchema,
  });

/** The forms that Codex was given for the turns of an agent, in order. */
const forms = () =>
  ctx.daemon.codex
    .requests("turn/start")
    .filter(({ params }) => JSON.stringify(params.input).includes("Say hello"))
    .map(({ params }) => params.outputSchema);

describe("the form of an answer", () => {
  test("Codex gets it for the first message, with every field required, and not for the next one", async () => {
    const item = { type: "object", properties: { severity: { type: "string" }, line: { type: "number" } } };
    const { id } = await create({
      type: "object",
      properties: { summary: { type: "string" }, findings: { type: "array", items: item } },
      required: ["findings"],
    });
    expect((await ctx.client.waitForFinish(id, 10_000)).status).toBe("idle");
    await ctx.client.sendMessage(id, "Say hello again");
    expect((await ctx.client.waitForFinish(id, 10_000)).status).toBe("idle");
    const strict = { required: ["severity", "line"], additionalProperties: false };
    expect(forms()).toEqual([
      {
        type: "object",
        properties: { summary: { type: "string" }, findings: { type: "array", items: { ...item, ...strict } } },
        required: ["findings", "summary"],
        additionalProperties: false,
      },
      undefined,
    ]);
  });

  test("the agent shows why Codex cannot take a form", async () => {
    const { id } = await create({ type: "object", additionalProperties: true });
    await expect.poll(async () => (await ctx.client.fetchAgent(id))?.agent.status, { timeout: 10_000 }).toBe("error");
    expect((await ctx.client.fetchAgent(id))?.agent.lastError).toBe(
      "Codex structured outputs require $ to set additionalProperties to false for object schemas.",
    );
    expect(forms()).toEqual([]);
  });
});
