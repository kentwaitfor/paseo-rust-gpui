// After Paseo 0.22.4, packages/server/src/server/agent/providers/opencode-retry-timeout.local.e2e.test.ts.
// What changed:
// - It runs OpenCode 2. Paseo's test runs OpenCode 1, which the port leaves out for now.
// - With OpenCode 2, Paseo shows nothing while OpenCode waits to try again. With OpenCode 1 it shows the error, and
//   Paseo's test looks for that.
// - A client talks to the daemon. Paseo's test calls the provider.
// - The real `opencode` runs, with a scripted model. The test is skipped if it is not installed.
import http from "node:http";
import type { AddressInfo } from "node:net";
import { setTimeout as delay } from "node:timers/promises";
import { expect, test } from "vitest";
import { createDaemonTestContext } from "../../../support/daemon-test-context.ts";
import { LiveAgent } from "../../../support/live-agent.ts";
import { ScriptedOpenCodeService } from "../../../support/opencode-service.ts";

test.runIf(process.env.PARITY_OPENCODE)(
  "does not fail an active OpenCode provider retry before the advertised retry delay elapses",
  async () => {
    const requestLog: number[] = [];
    const flaky = http.createServer((request, response) => {
      request.resume();
      if (request.method !== "POST" || request.url !== "/v1/chat/completions") {
        response.writeHead(404, { "content-type": "application/json" }).end(JSON.stringify({ error: "not found" }));
        return;
      }
      requestLog.push(Date.now());
      const error = {
        message: `engine overloaded request ${requestLog.length}`,
        type: "server_error",
        code: "server_error",
      };
      response.writeHead(503, { "content-type": "application/json", "retry-after-ms": "15000" });
      response.end(JSON.stringify({ error }));
    });
    await new Promise<void>((resolve) => flaky.listen(0, "127.0.0.1", resolve));
    const { port } = flaky.address() as AddressInfo;
    const service = await ScriptedOpenCodeService.start({ modelUrl: `http://127.0.0.1:${port}/v1` });
    const context = await createDaemonTestContext({
      realOpenCode: true,
      providerOverrides: { opencode: { env: service.ownedEnvironment } },
    });
    try {
      const { client, daemon } = context;
      const agent = await LiveAgent.create(client, {
        provider: "opencode",
        cwd: daemon.workDir,
        model: "test/test-model",
      });
      await client.sendMessage(agent.id, "Say hello.");
      await delay(12_000);

      expect(requestLog.length).toBeGreaterThan(0);
      expect(await agent.timeline()).toEqual([expect.objectContaining({ type: "user_message" })]);
      expect(await agent.state(), JSON.stringify(requestLog)).toMatchObject({ status: "running" });
      expect((await agent.state()).lastError ?? null).toBeNull();
    } finally {
      await context.cleanup();
      await service.stop();
      flaky.closeAllConnections();
      flaky.close();
    }
  },
  60_000,
);
