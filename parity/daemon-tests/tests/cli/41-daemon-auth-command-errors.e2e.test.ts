// From Paseo 0.22.4, packages/cli/tests/41-daemon-auth-command-errors.test.ts. Only the setup was changed: the command line program is the
// published one, and the daemon is that of the other tests.
import assert from "node:assert";
import { test } from "vitest";
import { startTestDaemon } from "../../support/cli-daemon.ts";
import { runLocalPaseo } from "../../support/cli.ts";

test("says that the password is missing or wrong", { timeout: 240_000 }, async () => {
  console.log("=== Daemon Auth Command Errors ===\n");

  const daemon = await startTestDaemon({
    env: { PASEO_PASSWORD: "shared-secret" },
  });

  async function lsError(password: string) {
    const result = await runLocalPaseo(["ls", "--json"], {
      PASEO_HOME: "",
      PASEO_HOST: `127.0.0.1:${daemon.port}`,
      PASEO_PASSWORD: password,
    });
    assert.notStrictEqual(result.exitCode, 0, "ls should fail without a valid password");
    return JSON.parse(result.stderr).error as {
      code: string;
      message: string;
      details: string;
    };
  }

  try {
    {
      console.log("Test 1: a client outside the daemon home needs PASEO_PASSWORD");
      const error = await lsError("");
      assert.strictEqual(error.code, "AUTH_REQUIRED");
      assert.match(error.message, /Password required/);
      assert.match(error.details, /PASEO_PASSWORD/);
      assert.doesNotMatch(error.details, /daemon start/);
      console.log("✓ network client is asked for PASEO_PASSWORD\n");
    }

    {
      console.log("Test 2: wrong password asks for PASEO_PASSWORD, not a daemon start");
      const error = await lsError("wrong-secret");
      assert.strictEqual(error.code, "AUTH_FAILED");
      assert.match(error.message, /Incorrect password/);
      assert.match(error.details, /PASEO_PASSWORD/);
      assert.doesNotMatch(error.details, /daemon start/);
      console.log("✓ wrong password points at PASEO_PASSWORD\n");
    }
  } finally {
    await daemon.stop();
  }

  console.log("=== Daemon Auth Command Errors Tests Passed ===");
});
