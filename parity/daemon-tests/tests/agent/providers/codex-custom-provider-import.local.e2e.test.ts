// After Paseo 0.22.4, packages/server/src/server/agent/providers/codex-custom-provider-import.local.e2e.test.ts.
// What changed:
// - A client talks to the daemon. Paseo's test calls the provider. The daemon that imports has a new home, because a
//   list for clients leaves out the sessions that agents have.
// - `codex` itself makes the older sessions, with the settings that Paseo's class gives it.
// - The real `codex` runs, with a scripted model. The tests are skipped if it is not installed.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { modelWith } from "../../../support/codex-model.ts";
import { CodexProgram } from "../../../support/codex-program.ts";
import { createDaemonTestContext } from "../../../support/daemon-test-context.ts";
import type { TestDaemonOptions } from "../../../support/daemon-program.ts";
import type { OwnModel } from "../../../support/own-model.ts";

const withCodex = Boolean(process.env.PARITY_CODEX);
const cleanups: (() => Promise<void> | void)[] = [];

afterEach(async () => {
  for (const cleanup of cleanups.splice(0).toReversed()) await cleanup();
});

async function setUp() {
  const root = realpathSync(mkdtempSync(path.join(os.tmpdir(), "codex-custom-import-")));
  cleanups.push(() => rmSync(root, { recursive: true, force: true }));
  const home = path.join(root, "home");
  const codexHome = path.join(home, ".codex");
  const cwd = path.join(root, "project");
  mkdirSync(codexHome, { recursive: true });
  mkdirSync(cwd);
  const model = await modelWith();
  cleanups.push(() => model.stop());
  /** Each daemon knows no agent yet, but `codex` keeps its sessions. */
  const newDaemon = async (options: TestDaemonOptions) => {
    rmSync(path.join(home, ".paseo"), { recursive: true, force: true });
    const context = await createDaemonTestContext({ ...options, paseoHomeRoot: home, workDir: cwd });
    cleanups.push(context.cleanup);
    return context;
  };
  return { codexHome, cwd, model, newDaemon };
}

const lastRequest = (model: OwnModel) => JSON.parse(model.requests.at(-1)!) as unknown;

describe.runIf(withCodex)("Codex custom provider import list", () => {
  test.each([
    { providerId: "my-codex", seedLegacy: false, seedBuiltin: false },
    { providerId: "ollama", seedLegacy: false, seedBuiltin: false },
    { providerId: "my-codex", seedLegacy: true, seedBuiltin: false },
    { providerId: "ollama", seedLegacy: false, seedBuiltin: true },
  ])(
    "lists and imports sessions for $providerId (legacy: $seedLegacy, native: $seedBuiltin)",
    async ({ providerId, seedLegacy, seedBuiltin }) => {
      const { codexHome, cwd, model, newDaemon } = await setUp();
      const baseUrl = `${model.url}/v1`;
      if (seedLegacy || seedBuiltin) {
        const codex = await CodexProgram.start(codexHome, cwd, {
          CODEX_OSS_BASE_URL: baseUrl,
          OPENAI_API_KEY: "test-key",
        });
        const custom = {
          name: "My Codex",
          base_url: baseUrl,
          wire_api: "responses",
          env_key: "OPENAI_API_KEY",
          requires_openai_auth: false,
        };
        try {
          const { thread } = (await codex.request("thread/start", {
            cwd,
            model: "mock-model",
            config: {
              model_provider: providerId,
              model_providers: seedBuiltin ? {} : { [providerId]: custom },
            },
          })) as { thread: { id: string } };
          await codex.turn(thread.id, "hello from the legacy provider");
        } finally {
          await codex.stop();
        }
      }
      const options = {
        codexSettings: "",
        providerOverrides: {
          [providerId]: {
            extends: "codex",
            label: "My Codex",
            env: { OPENAI_BASE_URL: baseUrl, OPENAI_API_KEY: "test-key" },
          },
        },
      };
      const config = { provider: providerId, cwd, model: "mock-model" };
      const first = await newDaemon(options);
      const agent = await first.client.createAgent({ config });
      await first.client.sendMessage(agent.id, "hello from the custom provider");
      expect(await first.client.waitForFinish(agent.id, 60_000)).toMatchObject({ status: "idle", error: null });
      await first.cleanup();

      const { client } = await newDaemon(options);
      const listed = async (provider: string) =>
        (await client.fetchRecentProviderSessions({ cwd, providers: [provider] })).entries;
      const customSessions = await listed(providerId);

      expect(customSessions.map((entry) => entry.firstPromptPreview).sort()).toEqual(
        seedLegacy
          ? ["hello from the custom provider", "hello from the legacy provider"]
          : ["hello from the custom provider"],
      );
      expect(await listed("codex")).toEqual([]);

      const sessionToImport = seedLegacy
        ? customSessions.find((entry) => entry.firstPromptPreview === "hello from the legacy provider")!
        : customSessions[0]!;
      const imported = await client.importAgent({
        providerId,
        providerHandleId: sessionToImport.providerHandleId,
        cwd,
      });
      const requestsBeforeImportedTurn = model.requests.length;
      await client.sendMessage(imported.id, "hello again after import");
      expect(await client.waitForFinish(imported.id, 60_000)).toMatchObject({ status: "idle", error: null });
      expect(model.requests.length).toBeGreaterThan(requestsBeforeImportedTurn);
    },
    120_000,
  );
});

test.runIf(withCodex)(
  "import preserves the Codex thread model, reasoning effort, and Plan mode",
  async () => {
    const { codexHome, cwd, model, newDaemon } = await setUp();
    const codexSettings = [
      'model = "gpt-5.4-mini"',
      'model_reasoning_effort = "low"',
      'model_provider = "fixture"',
      "[model_providers.fixture]",
      'name = "Fixture"',
      'wire_api = "responses"',
      `base_url = "${model.url}/v1"`,
    ].join("\n");
    writeFileSync(path.join(codexHome, "config.toml"), codexSettings);
    const codex = await CodexProgram.start(codexHome, cwd);
    let sessionId: string;
    try {
      const { thread } = (await codex.request("thread/start", {
        cwd,
        model: "gpt-5.4",
        config: { model_reasoning_effort: "high" },
      })) as { thread: { id: string } };
      sessionId = thread.id;
      const collaborationMode = {
        mode: "plan",
        settings: { model: "gpt-5.4", reasoning_effort: "high", developer_instructions: null },
      };
      expect(await codex.turn(sessionId, "Reply done.", { collaborationMode })).toMatchObject({
        turn: { status: "completed" },
      });
    } finally {
      await codex.stop();
    }
    const expectedRequest = { model: "gpt-5.4", reasoning: { effort: "high" } };
    expect(lastRequest(model)).toMatchObject(expectedRequest);

    const { client } = await newDaemon({
      codexSettings,
      providerOverrides: { codex: { options: { service_tier: "fast" } } },
    });
    const agent = await client.importAgent({ provider: "codex", sessionId, cwd });
    const previousRequests = model.requests.length;
    await client.sendAgentMessage(agent.id, "Reply done again.");
    expect(await client.waitForFinish(agent.id, 30_000)).toMatchObject({ status: "idle" });
    expect(model.requests.length).toBeGreaterThan(previousRequests);
    expect(lastRequest(model)).toMatchObject(expectedRequest);
    expect(agent).toMatchObject({
      model: "gpt-5.4",
      thinkingOptionId: "high",
      runtimeInfo: { extra: { collaborationMode: "Plan" } },
      options: { plan_mode: true, service_tier: "default" },
    });
    await client.setAgentOptions(agent.id, { plan_mode: false });
    expect(await client.fetchAgent(agent.id)).toMatchObject({
      agent: {
        model: "gpt-5.4",
        thinkingOptionId: "high",
        runtimeInfo: { extra: { collaborationMode: "Default" } },
        options: { plan_mode: false, service_tier: "default" },
      },
    });
  },
  60_000,
);
