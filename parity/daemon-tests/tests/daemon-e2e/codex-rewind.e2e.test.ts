// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/codex-rewind.real.e2e.test.ts. What changed:
// - The real `codex` runs with a scripted model. The tests are skipped if it is not installed.
// - The model writes files with a shell command, because the scripted one has no tool for patches.
// - The tests under "what else Paseo does" are not from Paseo.
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { CodexStandIn, isRunning } from "../../support/codex-stand-in.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { type ModelEvent, OwnModel, send } from "../../support/own-model.ts";
import { fetchTimelineItems, textsOf, userMessageIdForToken } from "../../support/rewind-helpers.ts";

const codexTest = test.runIf(process.env.PARITY_CODEX);
const TURN_TIMEOUT_MS = 20_000;

const settings = (url: string) => `
model = "mock-model"
approval_policy = "never"
sandbox_mode = "danger-full-access"
model_provider = "mock_provider"

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "${url}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
`;

interface ModelInput {
  type: string;
  role?: string;
  content?: { text?: string }[];
}

const inputOf = (request: string) => (JSON.parse(request) as { input: ModelInput[] }).input;

/** What the model knows of the user's words. */
const heard = (request: string) =>
  inputOf(request)
    .filter(({ role }) => role === "user")
    .flatMap(({ content }) => content?.map(({ text }) => text ?? "") ?? [])
    .filter((text) => !text.startsWith("<"));

/** Runs the command of a prompt such as "RUN echo", and otherwise says "done". */
function answer(request: string, index: number): ModelEvent[] {
  const last = inputOf(request).at(-1);
  const command = last?.role === "user" ? /^RUN (.+)$/.exec(last.content?.[0]?.text ?? "")?.[1] : undefined;
  const item = command
    ? { type: "function_call", call_id: `call-${index}`, name: "exec_command", arguments: JSON.stringify({ cmd: command }) }
    : { type: "message", role: "assistant", id: `msg-${index}`, content: [{ type: "output_text", text: "done" }] };
  const usage = {
    input_tokens: 0,
    input_tokens_details: null,
    output_tokens: 0,
    output_tokens_details: null,
    total_tokens: 0,
  };
  const id = `resp-${index}`;
  return [
    { type: "response.created", response: { id } },
    { type: "response.output_item.done", item },
    { type: "response.completed", response: { id, usage } },
  ];
}

let root: string;
let model: OwnModel;
let ctx: DaemonTestContext;

const start = () =>
  createDaemonTestContext({
    codexSettings: settings(model.url),
    paseoHomeRoot: path.join(root, "home"),
    workDir: path.join(root, "work"),
  });

beforeAll(async () => {
  if (!process.env.PARITY_CODEX) return;
  root = mkdtempSync(path.join(tmpdir(), "codex-rewind-"));
  model = await OwnModel.start("/v1/responses", (response, index) =>
    send(response, answer(model.requests[index]!, index)),
  );
  ctx = await start();
}, 60_000);

afterAll(async () => {
  if (!process.env.PARITY_CODEX) return;
  await ctx.cleanup();
  await model.stop();
  rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
}, 60_000);

/** An agent in a folder of its own. */
async function launch(title: string) {
  const cwd = mkdtempSync(path.join(root, "project-"));
  const scratchPath = path.join(cwd, "rewind-scratch.txt");
  writeFileSync(scratchPath, "BASE\n", "utf8");
  const agent = await ctx.client.createAgent({
    provider: "codex",
    cwd,
    title,
    modeId: "full-access",
    model: "mock-model",
  });
  return { agentId: agent.id, cwd, scratchPath };
}

async function say(agentId: string, prompt: string): Promise<void> {
  await ctx.client.sendMessage(agentId, prompt);
  const finish = await ctx.client.waitForFinish(agentId, TURN_TIMEOUT_MS);
  expect(finish.status).toBe("idle");
  expect(finish.final?.lastError).toBeUndefined();
}

async function threadOf(agentId: string): Promise<string> {
  const id = (await ctx.client.fetchAgent({ agentId }))?.agent.persistence?.sessionId;
  expect(id).toMatch(/^[a-f0-9-]{36}$/);
  return id!;
}

const timeline = (agentId: string) => fetchTimelineItems(ctx.client, agentId);
const said = async (agentId: string) => textsOf(await timeline(agentId), "user_message");
const back = async (agentId: string, token: string) =>
  ctx.client.rewindAgent(agentId, userMessageIdForToken(await timeline(agentId), token), "conversation");

async function expectNothingSaid(agentId: string): Promise<void> {
  const items = await timeline(agentId);
  expect(textsOf(items, "user_message")).toEqual([]);
  expect(textsOf(items, "assistant_message")).toEqual([]);
}

describe("daemon E2E (codex with a scripted model) - rewind", () => {
  codexTest("rewinds a Codex conversation after a single edit turn while leaving the file edit on disk", async () => {
    const { agentId, scratchPath } = await launch("codex-rewind-single-edit");
    await say(agentId, "RUN echo CODEX_SINGLE_MARKER >> rewind-scratch.txt");
    await back(agentId, "CODEX_SINGLE_MARKER");
    await expectNothingSaid(agentId);
    expect(readFileSync(scratchPath, "utf8")).toBe("BASE\nCODEX_SINGLE_MARKER\n");
  }, 60_000);

  codexTest(
    "rewinds a Codex conversation after a single file-creation turn while leaving the created file on disk",
    async () => {
      const { agentId, cwd, scratchPath } = await launch("codex-rewind-single-create");
      const dummyPath = path.join(cwd, "codex-dummy.txt");
      await say(agentId, "RUN echo CODEX_CREATED > codex-dummy.txt");
      expect(existsSync(dummyPath)).toBe(true);
      await back(agentId, "CODEX_CREATED");
      expect(existsSync(dummyPath)).toBe(true);
      expect(existsSync(scratchPath)).toBe(true);
      await expectNothingSaid(agentId);
    },
    60_000,
  );

  codexTest("rewinds a Codex conversation to a forked thread while leaving file edits on disk", async () => {
    const { agentId, scratchPath } = await launch("codex-rewind-conversation");
    await say(agentId, "RUN echo CODEX_FIRST_MARKER >> rewind-scratch.txt");
    await say(agentId, "RUN echo CODEX_SECOND_MARKER >> rewind-scratch.txt");
    const oldThreadId = await threadOf(agentId);
    await back(agentId, "CODEX_FIRST_MARKER");
    expect(await threadOf(agentId)).not.toBe(oldThreadId);
    await expectNothingSaid(agentId);
    expect(readFileSync(scratchPath, "utf8")).toBe("BASE\nCODEX_FIRST_MARKER\nCODEX_SECOND_MARKER\n");
  }, 60_000);
});

describe("what else Paseo does", () => {
  codexTest("the model no longer knows the rest, and another rewind goes back further, also after a restart", async () => {
    const { agentId } = await launch("codex-rewind-again");
    for (const text of ["One", "Two", "Three"]) await say(agentId, text);
    await back(agentId, "Three");
    await say(agentId, "Four");
    expect(heard(model.requests.at(-1)!)).toEqual(["One", "Two", "Four"]);

    await ctx.cleanup();
    ctx = await start();
    await say(agentId, "Five");
    await back(agentId, "Two");
    expect(await said(agentId)).toEqual(["One"]);
    await say(agentId, "Six");
    expect(heard(model.requests.at(-1)!)).toEqual(["One", "Six"]);
  }, 90_000);

  codexTest("a message that was sent into a running turn takes the whole turn along", async () => {
    const { agentId } = await launch("codex-rewind-steered");
    await say(agentId, "One");
    await ctx.client.sendMessage(agentId, "RUN sleep 3");
    await expect
      .poll(async () => (await timeline(agentId)).some((item) => item.type === "tool_call"), { timeout: 10_000 })
      .toBe(true);
    await ctx.client.sendMessage(agentId, "steered", { activeTurnBehavior: "steer" });
    expect((await ctx.client.waitForFinish(agentId, TURN_TIMEOUT_MS)).status).toBe("idle");
    expect(await said(agentId)).toEqual(["One", "RUN sleep 3", "steered"]);
    await back(agentId, "steered");
    expect(await said(agentId)).toEqual(["One"]);
  }, 60_000);

  test("an agent whose program crashed is still open, and an archived one is not", async () => {
    const own = await createDaemonTestContext();
    try {
      const codex = new CodexStandIn(own.daemon.userHome);
      const { id } = await own.client.createAgent({ provider: "codex", cwd: own.daemon.workDir, title: "Rewind" });
      for (const text of ["One", "Two"]) {
        await own.client.sendMessage(id, text);
        await own.client.waitForFinish(id, TURN_TIMEOUT_MS);
      }
      const { pid } = codex.requests("turn/start").at(-1)!;
      process.kill(pid, "SIGKILL");
      await expect.poll(() => isRunning(pid)).toBe(false);
      const target = async (text: string) => userMessageIdForToken(await fetchTimelineItems(own.client, id), text);
      await own.client.rewindAgent(id, await target("Two"), "conversation");
      expect(textsOf(await fetchTimelineItems(own.client, id), "user_message")).toEqual(["One"]);

      await own.client.archiveAgent(id);
      await expect(own.client.rewindAgent(id, await target("One"), "conversation")).rejects.toThrow(
        `Unknown agent '${id}'`,
      );
    } finally {
      await own.cleanup();
    }
  }, 60_000);

  // Codex before 0.156 copies the whole conversation, and then takes turns off its end.
  test.each(["0.155.0", "0.180.0"])("goes back with Codex %s", async (version) => {
    const own = await createDaemonTestContext();
    try {
      const codex = new CodexStandIn(own.daemon.userHome);
      codex.pretendToBe(version);
      const { id } = await own.client.createAgent({ provider: "codex", cwd: own.daemon.workDir, title: "Rewind" });
      for (const text of ["One", "Two", "Three"]) {
        await own.client.sendMessage(id, text);
        await own.client.waitForFinish(id, TURN_TIMEOUT_MS);
      }
      const items = await fetchTimelineItems(own.client, id);
      await own.client.rewindAgent(id, userMessageIdForToken(items, "Two"), "conversation");
      expect(textsOf(await fetchTimelineItems(own.client, id), "user_message")).toEqual(["One"]);
      await own.client.sendMessage(id, "Four");
      await own.client.waitForFinish(id, TURN_TIMEOUT_MS);
      await own.client.rewindAgent(
        id,
        userMessageIdForToken(await fetchTimelineItems(own.client, id), "Four"),
        "conversation",
      );
      expect(textsOf(await fetchTimelineItems(own.client, id), "user_message")).toEqual(["One"]);

      const shortened = codex.requests("thread/rollback").map(({ params }) => params.numTurns);
      expect(shortened).toEqual(version === "0.155.0" ? [2, 1] : []);
      expect(codex.requests("thread/fork").map(({ params }) => "beforeTurnId" in params)).toEqual(
        version === "0.155.0" ? [false, false] : [true, true],
      );
    } finally {
      await own.cleanup();
    }
  }, 60_000);
});
