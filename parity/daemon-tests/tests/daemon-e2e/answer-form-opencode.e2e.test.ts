// This is our own test. It compares the port with Paseo 0.22.4, which checks the wanted form of an answer before
// OpenCode gets the message.
import { afterAll, beforeAll, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeAll(async () => {
  ctx = await createDaemonTestContext({ opencode: true });
});

afterAll(async () => {
  await ctx.cleanup();
}, 60_000);

/** The stand-in for OpenCode never gives the wanted form, so this stands for a message that got there. */
const SENT = "OpenCode finished without submitting the required structured output";
const named = { $id: "https://example.com/answer", type: "object" };

test.each([
  [{ type: "object", properties: { line: { type: "integer" } }, required: ["line"] }, SENT],
  [{ unknown: 1, $ref: "#/$defs/a", $defs: { a: { type: "string", format: "date" } } }, SENT],
  [
    { type: "nonsense" },
    "schema is invalid: data/type must be equal to one of the allowed values, data/type must be array, data/type must match a schema in anyOf",
  ],
  [
    { properties: { "a/b": { required: "a", minLength: -1.5 } } },
    "schema is invalid: data/properties/a~1b/minLength must be integer, data/properties/a~1b/minLength must be >= 0, data/properties/a~1b/required must be array",
  ],
  [{ $ref: "#/definitions/none" }, "can't resolve reference #/definitions/none from id #"],
  [
    { $schema: "https://json-schema.org/draft/2020-12/schema", type: "object" },
    'no schema with key or ref "https://json-schema.org/draft/2020-12/schema"',
  ],
  [named, SENT],
  [named, 'schema with key or id "https://example.com/answer" already exists'],
])("%j", { timeout: 60_000 }, async (outputSchema, error) => {
  const config = { provider: "opencode", cwd: ctx.daemon.workDir, modeId: "build", title: "Form" };
  const { id } = await ctx.client.createAgent({ ...config, initialPrompt: "Say hello", outputSchema });
  const state = async () => (await ctx.client.fetchAgent(id))?.agent;
  await expect.poll(async () => (await state())?.status, { timeout: 20_000 }).toBe("error");
  expect((await state())?.lastError).toBe(error);
});
