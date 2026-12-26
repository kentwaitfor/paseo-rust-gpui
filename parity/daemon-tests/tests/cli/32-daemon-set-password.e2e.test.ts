// After Paseo 0.22.4, packages/cli/tests/32-daemon-set-password.test.ts. That test calls the command's own code and
// checks the password with Paseo's. Here the published command asks in a terminal, and the daemon checks the password.
import assert from "node:assert";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "vitest";
import { startTestDaemon, type TestDaemonContext } from "../../support/cli-daemon.ts";
import { answerLocalPaseo, runLocalPaseo } from "../../support/cli.ts";

test("sets the password that the daemon asks for", { timeout: 240_000 }, async () => {
  const root = await mkdtemp(join(tmpdir(), "paseo-set-password-"));
  const paseoHome = join(root, ".paseo");
  const workDir = join(root, "work");
  const file = join(paseoHome, "config.json");
  let daemon: TestDaemonContext | undefined;

  const saved = async () => JSON.parse(await readFile(file, "utf-8"));
  const setPassword = (first: string, second: string) =>
    answerLocalPaseo(["daemon", "set-password", "--home", paseoHome], {
      "New daemon password": first,
      "Confirm daemon password": second,
    });
  const status = async (password?: string) => {
    const headers = password === undefined ? undefined : { Authorization: `Bearer ${password}` };
    return (await fetch(`http://127.0.0.1:${daemon!.port}/api/status`, { headers })).status;
  };

  try {
    await mkdir(workDir);
    await mkdir(paseoHome);
    const config = {
      version: 1,
      daemon: { listen: "127.0.0.1:9999", relay: { enabled: false } },
      app: { baseUrl: "https://app.paseo.sh" },
    };
    await writeFile(file, `${JSON.stringify(config, null, 2)}\n`);

    {
      const { exitCode, output } = await setPassword("shared-secret", "shared-secret");
      assert.strictEqual(exitCode, 0, output);
      assert.match(output, /Password written to /);
      const { daemon: written, ...rest } = await saved();
      assert.strictEqual(rest.app.baseUrl, "https://app.paseo.sh");
      assert.strictEqual(written.listen, "127.0.0.1:9999");
      assert.strictEqual(written.relay.enabled, false);
      assert.match(written.auth.password, /^\$2[aby]\$12\$/);
    }

    {
      const before = await saved();
      const { exitCode, output } = await setPassword("first-secret", "second-secret");
      assert.strictEqual(exitCode, 1, output);
      assert.match(output, /Passwords do not match/);
      assert.deepStrictEqual(await saved(), before);
    }

    {
      const pipedHome = join(root, "piped");
      await mkdir(pipedHome);
      const result = await runLocalPaseo(["daemon", "set-password", "--home", pipedHome, "--json"]);
      assert.strictEqual(result.exitCode, 1, result.stderr);
      const { error } = JSON.parse(result.stderr);
      assert.strictEqual(error.code, "PASSWORD_TTY_REQUIRED");
      assert.match(error.message, /needs a terminal/);
      assert.match(error.details, /PASEO_PASSWORD/);
      await assert.rejects(readFile(join(pipedHome, "config.json"), "utf-8"));
    }

    daemon = await startTestDaemon({ paseoHome, workDir });
    assert.deepStrictEqual([await status("shared-secret"), await status("first-secret"), await status()], [200, 401, 401]);

    {
      // The daemon that runs takes the new one at once.
      const { exitCode, output } = await setPassword("new-secret", "new-secret");
      assert.strictEqual(exitCode, 0, output);
      assert.match(output, /Daemon password updated\./);
      assert.deepStrictEqual([await status("new-secret"), await status("shared-secret")], [200, 401]);
    }

    {
      const removed = await runLocalPaseo(["daemon", "set-password", "--remove", "--home", paseoHome, "--json"]);
      assert.strictEqual(removed.exitCode, 0, removed.stderr);
      const { action, appliedLive } = JSON.parse(removed.stdout);
      assert.deepStrictEqual([action, appliedLive], ["password_removed", true]);
      assert.strictEqual(await status(), 200);
      assert.strictEqual((await saved()).daemon.auth, undefined);
    }
  } finally {
    await daemon?.stop();
    await rm(root, { recursive: true, force: true });
  }
});
