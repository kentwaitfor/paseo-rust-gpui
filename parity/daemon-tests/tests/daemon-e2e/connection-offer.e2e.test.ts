// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/connection-offer.e2e.test.ts. The daemon is a program here,
// so it is asked for the link instead of making one next to it. It also gets a relay on this machine: these tests are
// about the link, and must not make a connection to the hosted relay. The link still names that one, as by default.
import { mkdtemp, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { TestDaemon, daemonUnderTest } from "../../support/daemon-program.ts";
import { Daemon } from "../../../src/daemon.ts";
import { withoutProviders } from "../../../src/programs.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { LocalRelay } from "../../support/local-relay.ts";
import { decodeOffer, pairingUrl, useRelay } from "../../support/relay-context.ts";

describe("ConnectionOfferV2 (daemon E2E)", () => {
  let relay: LocalRelay;
  const env = () => ({
    ...useRelay(relay.port),
    PASEO_RELAY_PUBLIC_ENDPOINT: "relay.paseo.sh:443",
    PASEO_RELAY_PUBLIC_USE_TLS: "true",
    PASEO_PRIMARY_LAN_IP: "192.168.1.12",
    // The daemon chooses its own id here.
    PASEO_SERVER_ID: "",
  });

  beforeAll(async () => {
    relay = await LocalRelay.start();
  }, 90_000);

  afterAll(() => relay?.stop());

  test("emits relay-only offer URL with stable serverId", async () => {
    const daemon = await TestDaemon.start({ env: env() });
    try {
      const offerUrl = await pairingUrl(daemon);
      expect(offerUrl.startsWith("https://app.paseo.sh/#offer=")).toBe(true);

      const offer = decodeOffer(offerUrl);
      expect(offer.v).toBe(2);
      expect(typeof offer.serverId).toBe("string");
      expect(offer.serverId.length).toBeGreaterThan(0);
      expect(offer.serverId.startsWith("srv_")).toBe(true);
      expect(offer.relay.endpoint).toBe("relay.paseo.sh:443");
      expect(typeof offer.daemonPublicKeyB64).toBe("string");
      expect(offer.daemonPublicKeyB64.length).toBeGreaterThan(0);
      expect(() => Buffer.from(offer.daemonPublicKeyB64, "base64")).not.toThrow();

      expect("endpoints" in offer).toBe(false);
    } finally {
      await daemon.close();
    }
  });

  test("persists serverId and daemon keypair across daemon restarts", async () => {
    const paseoHomeRoot = await mkdtemp(path.join(await realpath(tmpdir()), "paseo-offer-home-"));
    try {
      const daemon1 = await TestDaemon.start({ env: env(), paseoHomeRoot });
      const offer1 = decodeOffer(await pairingUrl(daemon1).finally(() => daemon1.close()));
      const daemon2 = await TestDaemon.start({ env: env(), paseoHomeRoot });
      const offer2 = decodeOffer(await pairingUrl(daemon2).finally(() => daemon2.close()));

      expect(offer2.serverId).toBe(offer1.serverId);
      expect(offer2.daemonPublicKeyB64).toBe(offer1.daemonPublicKeyB64);
      expect(offer2.relay.endpoint).toBe(offer1.relay.endpoint);
    } finally {
      await rm(paseoHomeRoot, { recursive: true, force: true });
    }
  });

  // Paseo's test only waits until such a daemon listens. The relay is turned on for it here, so that the option counts.
  test("respects --no-relay (CLI) by not emitting a pairing offer", async () => {
    const userHome = await mkdtemp(path.join(await realpath(tmpdir()), "paseo-offer-e2e-"));
    const program = daemonUnderTest();
    try {
      const daemon = await Daemon.start(
        { ...program, args: [...program.args, "--no-relay"] },
        { userHome, logFile: path.join(userHome, "daemon-output.log"), env: { ...env(), PATH: withoutProviders("/usr/bin:/bin") } },
      );
      const client = new DaemonClient({ url: daemon.url });
      try {
        await client.connect();
        expect(await client.getDaemonPairingOffer()).toMatchObject({ url: "", relayEnabled: false });
      } finally {
        await client.close();
        await daemon.stop();
      }
    } finally {
      await rm(userHome, { recursive: true, force: true });
    }
  }, 30_000);
});
