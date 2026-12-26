// After Paseo 0.22.4, packages/server/src/server/agent/providers/opencode-v2-pending-approval.local.e2e.test.ts.
// What changed:
// - A client talks to the daemon. Paseo's tests call the provider.
// - The real `opencode` runs, with a scripted model. The tests are skipped if it is not installed.
import { afterEach, beforeEach, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";
import { LiveAgent } from "../../../support/live-agent.ts";
import { SCRIPTED_MODEL, ScriptedOpenCodeService, scriptedCall } from "../../../support/opencode-service.ts";

const openCodeTest = test.runIf(process.env.PARITY_OPENCODE);

let fixture: { service: ScriptedOpenCodeService; context: DaemonTestContext } | undefined;

beforeEach(async () => {
  if (!process.env.PARITY_OPENCODE) return;
  const service = await ScriptedOpenCodeService.start();
  const context = await createDaemonTestContext({
    realOpenCode: true,
    providerOverrides: { opencode: { env: service.ownedEnvironment } },
  });
  fixture = { service, context };
}, 60_000);

afterEach(async () => {
  await fixture?.context.cleanup();
  await fixture?.service.stop();
  fixture = undefined;
}, 60_000);

/** Starts a shell call that OpenCode holds for approval, and waits until Paseo lists it. */
async function startApprovalTurn(): Promise<{ agent: LiveAgent; requestId: string }> {
  const { client, daemon } = fixture!.context;
  const agent = await LiveAgent.create(client, {
    provider: "opencode",
    cwd: daemon.workDir,
    model: SCRIPTED_MODEL,
    providerOptions: { permission: { bash: "ask" } },
  });
  await client.sendMessage(agent.id, scriptedCall("shell", { command: "printf PASEO_PROBE", description: "Probe" }));
  await expect.poll(async () => (await agent.pending()).length, { timeout: 30_000 }).toBe(1);
  return { agent, requestId: (await agent.pending())[0]!.id };
}

openCodeTest(
  "a message sent while an approval is open clears the approval",
  async () => {
    const { agent } = await startApprovalTurn();
    await agent.client.sendAgentMessage(agent.id, "Never mind, reply OK.", { activeTurnBehavior: "steer" });
    await expect.poll(() => agent.pending(), { timeout: 10_000 }).toEqual([]);
  },
  120_000,
);

// OpenCode drops the approval of an interrupted tool call without a reply event.
openCodeTest(
  "stopping while an approval is open clears the approval",
  async () => {
    const { agent, requestId } = await startApprovalTurn();
    await agent.client.cancelAgent(agent.id);
    await expect.poll(() => agent.pending(), { timeout: 10_000 }).toEqual([]);
    // A client that still shows the card can answer it without an error.
    await agent.client.respondToPermission(agent.id, requestId, { behavior: "deny" });
    expect((await agent.state()).status).toBe("idle");
  },
  120_000,
);
