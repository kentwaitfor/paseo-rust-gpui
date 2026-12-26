// After Paseo 0.22.4, packages/server/src/server/daemon-e2e/codex-auto-review.local.e2e.test.ts. What changed:
// - What Codex says comes from its own output. Paseo's test takes it from the log of the daemon.
// - The command asks a closed port of this machine, not a real website.
// - It writes no report for people.
// - The real `codex` runs, with a scripted model. The tests are skipped if it is not installed.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, expect, test } from "vitest";
import { answerWith, modelWith, says } from "../../support/codex-model.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";
import { createMessageCollector } from "../../support/message-collector.ts";

const COMMAND = "python3 -c \"import urllib.request; urllib.request.urlopen('http://127.0.0.1:9', timeout=1)\"";

const approvalToolCall = () =>
  answerWith("resp-main-1", {
    type: "function_call",
    call_id: "call-write-outside",
    name: "exec_command",
    arguments: JSON.stringify({
      cmd: COMMAND,
      yield_time_ms: 1000,
      sandbox_permissions: "require_escalated",
      justification: "Probe auto-review approval routing.",
    }),
  });

const guardianApproval = () =>
  says(
    "resp-guardian-1",
    JSON.stringify({
      outcome: "allow",
      risk_level: "low",
      user_authorization: "high",
      rationale: "Test harness approves the isolated write.",
    }),
  );

const settings = (url: string) => `
model = "mock-model"
model_provider = "mock_provider"
approval_policy = "never"
sandbox_mode = "read-only"

[features]
guardian_approval = true

[model_providers.mock_provider]
name = "Mock provider"
base_url = "${url}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0
supports_websockets = false
`;

async function runScenario(modeId: "auto" | "auto-review") {
  const root = realpathSync(mkdtempSync(path.join(os.tmpdir(), `codex-auto-review-${modeId}-`)));
  const home = path.join(root, "home");
  const output = path.join(root, "codex-output.jsonl");
  const program = path.join(root, "codex");
  const model = await modelWith(
    approvalToolCall(),
    ...(modeId === "auto-review" ? [guardianApproval()] : []),
    says("resp-main-2", "done"),
  );
  mkdirSync(home);
  const codexHome = path.join(home, ".codex");
  writeFileSync(
    program,
    `#!/bin/sh\nCODEX_HOME="${codexHome}" "${process.env.PARITY_CODEX}" "$@" | tee -a "${output}"\n`,
  );
  chmodSync(program, 0o755);
  const daemon = await TestDaemon.start({
    paseoHomeRoot: home,
    codexSettings: settings(model.url),
    providerOverrides: { codex: { command: [program] } },
  });
  const client = new DaemonClient({ url: daemon.url, appVersion: "0.1.75" });
  const collector = createMessageCollector(client);

  try {
    await client.connect();
    const permissionEvents = client.observeEvents(["agent_permission_request", "agent_permission_resolved"]);
    permissionEvents.subscribe({ snapshot: () => {}, update: () => {} });
    await permissionEvents.ready;
    await client.fetchAgents({ subscribe: {} });

    const agent = await client.createAgent({
      provider: "codex",
      cwd: daemon.workDir,
      title: `codex-auto-review-${modeId}`,
      modeId,
      model: "mock-model",
      thinkingOptionId: "medium",
    });

    collector.clear();
    await client.sendAgentMessage(agent.id, "Run the scripted command.");

    if (modeId === "auto") {
      const permissionState = await client.waitForFinish(agent.id, 30_000);
      expect(permissionState.status).toBe("permission");
      const permission = permissionState.final?.pendingPermissions?.[0];
      expect(permission?.kind).toBe("tool");
      await client.respondToPermission(agent.id, permission!.id, { behavior: "deny" });
    }

    const finish = await client.waitForFinish(agent.id, 60_000);
    expect(finish.status).toBe("idle");

    const lines = existsSync(output) ? readFileSync(output, "utf8").split("\n").filter((line) => line.startsWith("{")) : [];
    return {
      asked: collector.messages.some(({ type }) => type === "agent_permission_request"),
      methods: lines.map((line) => (JSON.parse(line) as { method?: string }).method),
    };
  } finally {
    collector.unsubscribe();
    await client.close();
    await daemon.close();
    await model.stop();
    rmSync(root, { recursive: true, force: true });
  }
}

describe.runIf(process.env.PARITY_CODEX)("daemon E2E (real codex) - Auto-review mode", () => {
  test("Auto-review routes on-request approvals through the Codex auto-reviewer subagent", async () => {
    const { asked, methods } = await runScenario("auto-review");

    expect(methods).toContain("item/autoApprovalReview/started");
    expect(methods).toContain("item/autoApprovalReview/completed");
    expect(methods).not.toContain("item/commandExecution/requestApproval");
    expect(asked).toBe(false);
  }, 90_000);

  test("Default Permissions surfaces the same approval as a client permission request", async () => {
    const { asked, methods } = await runScenario("auto");

    expect(methods).toContain("item/commandExecution/requestApproval");
    expect(methods).not.toContain("item/autoApprovalReview/started");
    expect(methods).not.toContain("item/autoApprovalReview/completed");
    expect(asked).toBe(true);
  }, 90_000);
});
