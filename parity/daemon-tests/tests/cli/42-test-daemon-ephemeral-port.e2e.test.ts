// From Paseo 0.22.4, packages/cli/tests/42-test-daemon-ephemeral-port.test.ts. Only the setup was changed: the command line program is the
// published one, and the daemon is that of the other tests.
import assert from "node:assert/strict";
import { test } from "vitest";
import { runPaseoCli, startTestDaemon } from "../../support/cli-daemon.ts";

test("finds a daemon that chose its port itself", { timeout: 240_000 }, async () => {
  // Port zero leaves allocation to the listening daemon, with no reserve/release gap.
  const daemon = await startTestDaemon({ port: 0 });
  try {
    assert(daemon.port > 0, "the helper returns the port the daemon actually bound");
    assert.equal(daemon.wsUrl, `ws://127.0.0.1:${daemon.port}`);
    const result = await runPaseoCli(daemon, ["agent", "ls", "--host", daemon.wsUrl, "--json"]);
    assert.equal(result.exitCode, 0, result.stderr);
    assert.deepEqual(JSON.parse(result.stdout), []);
  } finally {
    await daemon.stop();
  }
});
