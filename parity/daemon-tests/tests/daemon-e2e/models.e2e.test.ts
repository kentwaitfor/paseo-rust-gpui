// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/models.e2e.test.ts. Only the setup was changed. The daemon
// is a program of its own here, so the test of Antigravity's late page waits for real, and Antigravity takes the place
// of Muse as the missing program. The tests with updates of
// the providers' programs and with goose, fx and Hoplite are left out, and so is the one with the real `agy`.
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { describe, expect, test, vi } from "vitest";
import type { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

const STAND_INS = path.join(import.meta.dirname, "..", "..", "stand-ins");

describe("listProviderModels", () => {
  test.each(["codex", "claude", "opencode"])(
    "returns model list for the provider %s",
    { timeout: 60_000 },
    async (provider) => {
      const ctx = await createDaemonTestContext({ claude: true, opencode: true });
      try {
        const result = await ctx.client.listProviderModels(provider);

        expect(result.provider).toBe(provider);
        expect(result.error).toBeNull();
        expect(result.fetchedAt).toBeTruthy();
        expect(result.models?.length).toBeGreaterThan(0);
        const model = result.models![0]!;
        expect(model.provider).toBe(provider);
        expect(model.id).toBeTruthy();
        expect(model.label).toBeTruthy();
      } finally {
        await ctx.cleanup();
      }
    },
  );
});

test("Antigravity returns a late full page before Import Session times out", { timeout: 120_000 }, async () => {
  const controlDir = await temporaryFolder("paseo-antigravity-listing-");
  const ctx = await createDaemonTestContext({
    mcpEnabled: false,
    providerOverrides: {
      antigravity: {
        enabled: true,
        command: [
          process.execPath,
          path.join(STAND_INS, "antigravity-sessions.cjs"),
          "--stall-after-first-page",
          controlDir,
        ],
        paseoTools: { enabled: false },
      },
    },
  });
  const providers = ["antigravity"];
  try {
    await ctx.client.refreshProvidersSnapshot({ cwd: ctx.daemon.workDir, providers });
    const asked = Date.now();
    const result = ctx.client.fetchRecentProviderSessions({ providers });
    result.catch(() => undefined);
    const firstPage = path.join(controlDir, "first-page");
    await vi.waitFor(() => expect(existsSync(firstPage)).toBe(true), 10_000);
    const pid = Number(await readFile(firstPage, "utf8"));
    await delay(asked + 55_000 - Date.now());
    // The program is asked for a second page after this one, but never answers.
    await writeFile(path.join(controlDir, "release-first-page"), "");

    const recent = await result;
    expect(recent.entries.map((session) => session.title)).toEqual(
      Array.from({ length: 20 }, (_, index) => `September session ${index}`),
    );
    await vi.waitFor(() => expect(() => process.kill(pid, 0)).toThrow("ESRCH"), 10_000);
  } finally {
    await ctx.cleanup();
    await rm(controlDir, { recursive: true, force: true });
  }
});

test(
  "answers a directory the client never asked about with a hash it already holds",
  { timeout: 60_000 },
  async () => {
    const root = await temporaryFolder("paseo-known-hashes-");
    // Both exist, because Antigravity's error names a folder that is missing.
    await Promise.all(["repo", "worktree"].map((name) => mkdir(path.join(root, name))));
    const ctx = await createDaemonTestContext({ mcpEnabled: false });
    const settled = (cwd: string) =>
      vi.waitFor(
        async () => {
          const snapshot = await ctx.client.getProvidersSnapshot({ cwd });
          expect(snapshot.entries.map((entry) => entry.status)).not.toContain("loading");
          return snapshot;
        },
        { timeout: 30_000 },
      );
    try {
      const repo = await settled(path.join(root, "repo"));
      expect(repo.entries.some((entry) => entry.status === "ready")).toBe(true);
      const worktree = path.join(root, "worktree");
      // The daemon discovers the worktree on its own; this client has no hash recorded for it.
      expect((await settled(worktree)).snapshotHash).toBe(repo.snapshotHash);

      const reply = await ctx.client.getProvidersSnapshot({
        cwd: worktree,
        knownHashes: ["another-held-hash", repo.snapshotHash!],
      });
      expect(reply).toMatchObject({
        notModified: true,
        snapshotHash: repo.snapshotHash,
        entries: [],
      });
    } finally {
      await ctx.cleanup();
      await rm(root, { recursive: true, force: true });
    }
  },
);

test(
  "provider installation reaches the client: version unchanged, Install link when missing",
  { timeout: 60_000 },
  async () => {
    const ctx = await createDaemonTestContext({
      mcpEnabled: false,
      providerOverrides: { antigravity: { enabled: true, command: ["paseo-e2e-missing-agy"] } },
    });
    try {
      expect(ctx.client.getLastServerInfoMessage()?.features?.providerInstallation).toBe(true);
      const codex = await ctx.client.inspectProviderInstallation("codex");
      expect(codex).toMatchObject({
        provider: "codex",
        error: null,
        installation: {
          installUrl: expect.stringMatching(/^https:/),
          inspection: { status: "installed", version: expect.stringContaining("0.180.0") },
        },
      });
      await expect(ctx.client.inspectProviderInstallation("antigravity")).resolves.toMatchObject({
        provider: "antigravity",
        error: null,
        installation: {
          installUrl: "https://antigravity.google/docs/getting-started?tab=cli",
          inspection: { status: "not_installed" },
        },
      });
    } finally {
      await ctx.cleanup();
    }
  },
);

async function withRestartedThinkingChat(
  { loadModel, savedMode }: { loadModel: string; savedMode?: string },
  run: (client: DaemonClient, agentId: string) => Promise<void>,
): Promise<void> {
  const root = await temporaryFolder("paseo-acp-thinking-resume-");
  const options = {
    paseoHomeRoot: root,
    workDir: root,
    mcpEnabled: false,
    providerOverrides: {
      "thinking-fixture": {
        extends: "acp",
        label: "Thinking fixture",
        env: { ACP_TEST_LOAD_MODEL: loadModel, ACP_TEST_SAVED_MODE: savedMode ?? "" },
        command: [process.execPath, path.join(STAND_INS, "acp-thinking-levels.cjs")],
      },
    },
  };
  try {
    const first = await createDaemonTestContext(options);
    let agentId: string;
    try {
      const agent = await first.client.createAgent({
        provider: "thinking-fixture",
        cwd: root,
        model: "second-model",
        modeId: savedMode,
        thinkingOptionId: "max",
      });
      agentId = agent.id;
      expect(agent.thinkingOptionId).toBe("max");
      await first.client.sendMessage(agentId, "Save this conversation");
      expect((await first.client.waitForFinish(agentId, 10_000)).status).toBe("idle");
    } finally {
      await first.cleanup();
    }

    const restarted = await createDaemonTestContext(options);
    try {
      await run(restarted.client, agentId);
    } finally {
      await restarted.cleanup();
    }
  } finally {
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}

async function temporaryFolder(name: string): Promise<string> {
  return realpath(await mkdtemp(path.join(os.tmpdir(), name)));
}

test.each([
  { scenario: "the saved model loaded", loadModel: "second-model", savedMode: undefined },
  { scenario: "the saved model restored", loadModel: "startup-model", savedMode: undefined },
  { scenario: "the saved mode restored", loadModel: "second-model", savedMode: "plan" },
])(
  "reopens an ACP chat with a rejected saved thinking level with $scenario",
  async ({ loadModel, savedMode }) => {
    await withRestartedThinkingChat({ loadModel, savedMode }, async (client, agentId) => {
      await client.refreshAgent(agentId);
      const timeline = await client.fetchAgentTimeline(agentId, { limit: 40 });
      expect(timeline.entries.map(({ item }) => item)).toContainEqual(
        expect.objectContaining({
          type: "assistant_message",
          text: "Response from the saved session",
        }),
      );
      expect((await client.fetchAgent(agentId))?.agent.runtimeInfo?.thinkingOptionId).toBe("high");

      // Interactive writes still surface a provider rejection.
      await expect(client.setAgentThinkingOption(agentId, "max")).rejects.toThrow("Invalid params");
      await client.setAgentThinkingOption(agentId, "low");
      expect((await client.fetchAgent(agentId))?.agent).toMatchObject({
        thinkingOptionId: "low",
        runtimeInfo: { thinkingOptionId: "low" },
      });
    });
  },
  60_000,
);

test("publishes the thinking level returned by live ACP mode and model switches", async () => {
  await withRestartedThinkingChat(
    { loadModel: "second-model", savedMode: "plan" },
    async (client, agentId) => {
      await client.setAgentThinkingOption(agentId, "low");

      await client.setAgentMode(agentId, "agent");
      await client.setAgentMode(agentId, "plan");
      expect((await client.fetchAgent(agentId))?.agent).toMatchObject({
        thinkingOptionId: "high",
        runtimeInfo: { modeId: "plan", thinkingOptionId: "high" },
      });

      await client.setAgentThinkingOption(agentId, "low");
      await client.setAgentModel(agentId, "startup-model");
      expect((await client.fetchAgent(agentId))?.agent).toMatchObject({
        thinkingOptionId: "low",
        runtimeInfo: { model: "startup-model", thinkingOptionId: "low" },
      });

      await client.setAgentModel(agentId, "second-model");
      expect((await client.fetchAgent(agentId))?.agent).toMatchObject({
        thinkingOptionId: "high",
        runtimeInfo: { model: "second-model", thinkingOptionId: "high" },
      });
    },
  );
}, 60_000);
