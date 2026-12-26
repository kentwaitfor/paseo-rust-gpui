// After Paseo 0.22.4, packages/server/src/server/agent/providers/opencode-bridge.local.e2e.test.ts.
// What changed:
// - Only the tests of OpenCode 2 are here. The port leaves OpenCode 1 out for now.
// - A client talks to the daemon. Paseo's tests call the provider.
// - The agent renames its own workspace with Paseo's tool, which knows only from the caller which one that is. Paseo's
//   test adds a tool that says who called.
// - The program is the one in PARITY_OPENCODE. Paseo's test installs version 2.0.10 from the web.
// - The model is a scripted one. The tests are skipped if `opencode` is not installed.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";
import { LiveAgent } from "../../../support/live-agent.ts";
import { SCRIPTED_MODEL, ScriptedOpenCodeService, scriptedCall } from "../../../support/opencode-service.ts";

describe.runIf(process.env.PARITY_OPENCODE)("OpenCode 2 and the daemon", () => {
  let service: ScriptedOpenCodeService;
  let context: DaemonTestContext;

  beforeEach(async () => {
    service = await ScriptedOpenCodeService.start();
    context = await createDaemonTestContext({
      realOpenCode: true,
      providerOverrides: { opencode: { env: service.ownedEnvironment } },
    });
  }, 60_000);

  afterEach(async () => {
    await context?.cleanup();
    await service?.stop();
  }, 60_000);

  test("v2 native tool bridge preserves caller identity", async () => {
    const { client, daemon } = context;
    const other = await client.createWorkspace({ source: { kind: "directory", path: daemon.workDir } });
    const agent = await LiveAgent.create(client, {
      provider: "opencode",
      cwd: daemon.workDir,
      model: SCRIPTED_MODEL,
      featureValues: { auto_accept: true },
      env: { PASEO_TEST_SCOPE: "V2_ENV_OK" },
    });
    const { workspaceId } = await agent.state();
    const result = await agent.run(scriptedCall("paseo_rename_workspace", { title: "paseo-v2-caller" }));
    const { entries } = await client.fetchWorkspaces();
    const named = entries.filter(({ title }) => title === "paseo-v2-caller").map(({ id }) => id);
    expect(named).toEqual([workspaceId]);
    expect(other.error).toBeNull();
    const environment = await agent.run(
      scriptedCall("shell", { command: "printf '%s' \"$PASEO_TEST_SCOPE\"", description: "Print scope" }),
    );
    expect(environment.finalText).toContain("V2_ENV_OK");
    expect(result.timeline).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ type: "tool_call", name: "paseo_rename_workspace", status: "completed" }),
      ]),
    );
  }, 120_000);

  test("versioned runtime v2 discovers models and preserves a native session handle", async () => {
    const { client, daemon } = context;
    const cwd = daemon.workDir;
    expect((await client.listProviderModels("opencode", { cwd })).models?.length).toBeGreaterThan(0);
    const { modes } = await client.listProviderModes("opencode", { cwd });
    expect(modes?.map((mode) => mode.id)).toContain("build");
    const agent = await LiveAgent.create(client, { provider: "opencode", cwd, modeId: "build" });
    const handle = async () => (await agent.state()).persistence?.nativeHandle;
    const original = await handle();
    expect(original).toBeTruthy();
    expect(await agent.timeline()).toEqual([]);
    await client.refreshAgent(agent.id);
    expect(await handle()).toBe(original);
    expect(await agent.timeline()).toEqual([]);
  }, 120_000);
});
