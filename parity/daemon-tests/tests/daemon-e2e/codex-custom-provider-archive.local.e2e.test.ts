// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/codex-custom-provider-archive.local.e2e.test.ts.
// What changed:
// - A client asks for the list. It leaves out sessions that an agent has and tells how many, so these count too.
// - The real `codex` runs, with a scripted model. The test is skipped if it is not installed.
import { afterEach, describe, expect, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";
import { modelWith } from "../../support/codex-model.ts";

const codexTest = test.runIf(process.env.PARITY_CODEX);

describe("Codex custom provider archive", () => {
  const cleanups: (() => Promise<void>)[] = [];

  afterEach(async () => {
    for (const cleanup of cleanups.splice(0).toReversed()) await cleanup();
  });

  codexTest(
    "archiving hides the session from Import session and unarchiving lists it again",
    async () => {
      const model = await modelWith();
      cleanups.push(() => model.stop());
      const { client, daemon, cleanup } = await createDaemonTestContext({
        codexSettings: "",
        providerOverrides: {
          "my-codex": {
            extends: "codex",
            label: "My Codex",
            env: { OPENAI_BASE_URL: `${model.url}/v1`, OPENAI_API_KEY: "test-key" },
          },
        },
      });
      cleanups.push(cleanup);
      const cwd = daemon.workDir;

      const agent = await client.createAgent({
        config: { provider: "my-codex", cwd, model: "mock-model", modeId: "full-access" },
      });
      await client.sendMessage(agent.id, "hello from the custom provider");
      expect(await client.waitForFinish(agent.id, 60_000)).toMatchObject({ status: "idle", error: null });
      const importable = async () => {
        const found = await client.fetchRecentProviderSessions({ cwd, providers: ["my-codex"] });
        return found.entries.length + (found.filteredAlreadyImportedCount ?? 0);
      };
      expect(await importable()).toBe(1);

      await client.archiveAgent(agent.id);
      expect(await importable()).toBe(0);

      await client.refreshAgent(agent.id);
      expect(await importable()).toBe(1);
    },
    120_000,
  );
});
