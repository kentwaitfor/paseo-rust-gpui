// From Paseo 0.22.4, packages/cli/tests/17-onboard.test.ts. Only the setup was changed: the command line program is the
// published one, and it starts the daemon under test.
import assert from "node:assert";
import { readFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runLocalPaseo } from "../../support/cli.ts";
import { freePort } from "../../../src/daemon.ts";
import { test } from "vitest";
import { $ } from "../../support/shell.ts";

test("paseo sets up and starts the daemon", { timeout: 240_000 }, async () => {
  console.log("=== Onboarding Command ===\n");

  const paseoHome = await mkdtemp(join(tmpdir(), "paseo-onboard-home-"));
  const port = await freePort();

  try {
    const configured = await runLocalPaseo([
      "daemon",
      "config",
      "set",
      "daemon.listen",
      `127.0.0.1:${port}`,
      "--home",
      paseoHome,
    ]);
    assert.strictEqual(configured.exitCode, 0, configured.stderr);
    // No relay is there, so that the test does not reach the hosted one.
    const relay = ["daemon", "config", "set", "daemon.relay.endpoint", "127.0.0.1:1", "--home", paseoHome];
    assert.strictEqual((await runLocalPaseo(relay)).exitCode, 0);

    console.log("Test 1: `paseo` runs blocking onboarding without implicit relay pairing");
    const onboard = await $`PASEO_HOME=${paseoHome} PASEO_PAIRING_QR=0 npx paseo`.nothrow();

    assert.strictEqual(
      onboard.exitCode,
      0,
      `onboard should succeed:\nstdout:\n${onboard.stdout}\nstderr:\n${onboard.stderr}`,
    );
    assert(!onboard.stdout.includes("Scan to pair"), "onboard output should not include scan header");
    assert(!onboard.stdout.includes("#offer="), "onboard output should not include a pairing offer");
    assert(
      onboard.stdout.includes("Daemon is running with relay off"),
      "onboard output should explain the direct connection path",
    );
    assert(
      onboard.stdout.includes("CLI quick reference"),
      "onboard output should include CLI quick reference",
    );
    assert(onboard.stdout.includes("paseo --help"), "onboard output should include --help shortcut");
    assert(onboard.stdout.includes("paseo ls"), "onboard output should include ls shortcut");
    assert(
      onboard.stdout.includes(`paseo run --home ${JSON.stringify(paseoHome)} "your prompt"`),
      "onboard output should include a run shortcut for the selected home",
    );
    assert(onboard.stdout.includes("paseo status"), "onboard output should include status shortcut");
    assert(
      onboard.stdout.includes(join(paseoHome, "daemon.log")),
      "onboard output should include daemon log path",
    );

    const status =
      await $`PASEO_HOME=${paseoHome} npx paseo daemon status --home ${paseoHome}`.nothrow();
    assert.strictEqual(status.exitCode, 0, `daemon status should succeed: ${status.stderr}`);
    assert(status.stdout.includes("running"), "daemon should be running when onboarding exits");
    console.log("✓ onboarding keeps relay disabled and waits for daemon readiness\n");

    console.log("Test 2: --no-relay suppresses pairing for an already-running daemon");
    const enableRelay =
      await $`PASEO_HOME=${paseoHome} npx paseo daemon pair --home ${paseoHome} --relay`.nothrow();
    assert.strictEqual(enableRelay.exitCode, 0, `relay enable should succeed: ${enableRelay.stderr}`);
    assert(enableRelay.stdout.includes("#offer="), "relay enable should produce a pairing offer");

    const noRelayOnboard = await $`PASEO_HOME=${paseoHome} npx paseo --no-relay`.nothrow();
    assert.strictEqual(
      noRelayOnboard.exitCode,
      0,
      `--no-relay onboarding should succeed: ${noRelayOnboard.stderr}`,
    );
    assert(
      !noRelayOnboard.stdout.includes("#offer="),
      "--no-relay onboarding should not include a pairing offer",
    );
    console.log("✓ --no-relay suppresses pairing for an already-running daemon\n");

    console.log("Test 3: non-interactive onboarding persists voice disabled config");
    const configRaw = await readFile(join(paseoHome, "config.json"), "utf-8");
    const config = JSON.parse(configRaw) as {
      features?: {
        dictation?: { enabled?: boolean };
        voiceMode?: { enabled?: boolean };
      };
    };

    assert.strictEqual(
      config.features?.dictation?.enabled,
      false,
      "dictation.enabled should be false",
    );
    assert.strictEqual(
      config.features?.voiceMode?.enabled,
      false,
      "voiceMode.enabled should be false",
    );
    const daemonLog = await readFile(join(paseoHome, "daemon.log"), "utf-8");
    assert(
      !daemonLog.includes("Ensuring local speech models"),
      "daemon should not attempt local speech model setup when voice is disabled",
    );
    console.log("✓ non-interactive run persisted voice disabled choices\n");
  } finally {
    await $`PASEO_HOME=${paseoHome} npx paseo daemon stop --home ${paseoHome} --force`.nothrow();
    await rm(paseoHome, { recursive: true, force: true });
  }

  console.log("=== Onboarding tests passed ===");
});
