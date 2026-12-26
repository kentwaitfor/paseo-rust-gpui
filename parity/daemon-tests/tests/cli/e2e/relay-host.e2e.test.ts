// From Paseo 0.22.4, packages/cli/tests/e2e/relay-host.test.ts. Only the setup was changed: the command line program is the
// published one, the daemon is that of the other tests, and the relay is started as in the other tests of it. It runs on
// this machine only.
import net from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { parseConnectionOfferFromUrl } from "@getpaseo/protocol/connection-offer";
import { buildRelayWebSocketUrl } from "@getpaseo/protocol/daemon-endpoints";
import { generateLocalPairingOffer } from "@getpaseo/server/pairing";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { WebSocket } from "ws";
import { createE2ETestContext } from "../../../support/cli-daemon.ts";
import { LocalRelay } from "../../../support/local-relay.ts";

const STARTUP_HOOK_TIMEOUT_MS = 120_000;
const SHUTDOWN_TIMEOUT_MS = 15_000;

async function withSlowRelay<T>(
  relayPort: number,
  run: (endpoint: string) => Promise<T>,
): Promise<T> {
  const clients = new Set<net.Socket>();
  const proxy = net.createServer((client) => {
    clients.add(client);
    // Delay the client handshake past the old 15-second command deadline.
    const connect = setTimeout(() => {
      const relay = net.connect(relayPort, "127.0.0.1");
      relay.on("error", () => client.destroy());
      relay.on("close", () => client.destroy());
      client.on("close", () => relay.destroy());
      client.pipe(relay).pipe(client);
    }, 17_000);
    client.on("error", () => client.destroy());
    client.on("close", () => {
      clearTimeout(connect);
      clients.delete(client);
    });
  });
  await new Promise<void>((resolve, reject) => {
    proxy.once("error", reject);
    proxy.listen(0, "127.0.0.1", resolve);
  });
  try {
    const address = proxy.address();
    if (!address || typeof address === "string") throw new Error("Relay proxy did not bind TCP");
    return await run(`127.0.0.1:${address.port}`);
  } finally {
    for (const client of clients) client.destroy();
    await new Promise<void>((resolve) => proxy.close(() => resolve()));
  }
}

async function probeRelayConnection(offerUrl: string): Promise<boolean> {
  const offer = parseConnectionOfferFromUrl(offerUrl);
  if (!offer) return false;
  const url = buildRelayWebSocketUrl({
    endpoint: offer.relay.endpoint,
    useTls: false,
    serverId: offer.serverId,
    role: "client",
  });
  const client = new DaemonClient({
    url,
    clientId: `relay-probe-${Date.now()}`,
    clientType: "cli",
    connectTimeoutMs: 4000,
    e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
    reconnect: { enabled: false },
    webSocketFactory: (target: string, opts?: { headers?: Record<string, string> }) =>
      new WebSocket(target, { headers: opts?.headers }) as unknown as ReturnType<
        NonNullable<ConstructorParameters<typeof DaemonClient>[0]["webSocketFactory"]>
      >,
  });
  try {
    await client.connect();
    return true;
  } catch {
    return false;
  } finally {
    await client.close().catch(() => {});
  }
}

async function waitForDaemonRelayRegistered(offerUrl: string, timeoutMs = 30_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await probeRelayConnection(offerUrl)) return;
    await sleep(500);
  }
  throw new Error("Daemon failed to register with the relay within timeout");
}

describe("CLI --host offer URL via relay", () => {
  let relayPort: number;
  let relay: LocalRelay | null = null;
  let ctx: Awaited<ReturnType<typeof createE2ETestContext>> | null = null;
  let offerUrl: string;

  beforeAll(async () => {
    relay = await LocalRelay.start();
    relayPort = relay.port;

    const relayEndpoint = `127.0.0.1:${relayPort}`;
    ctx = await createE2ETestContext({
      timeout: 60_000,
      env: {
        PASEO_RELAY_ENABLED: "true",
        PASEO_RELAY_ENDPOINT: relayEndpoint,
        PASEO_RELAY_PUBLIC_ENDPOINT: relayEndpoint,
      },
    });

    const offer = await generateLocalPairingOffer({
      paseoHome: ctx.paseoHome,
      relayEnabled: true,
      relayEndpoint,
      relayPublicEndpoint: relayEndpoint,
      includeQr: false,
    });
    if (!offer.url) throw new Error("generateLocalPairingOffer returned no URL");
    offerUrl = offer.url;

    await waitForDaemonRelayRegistered(offerUrl, 30_000);
  }, STARTUP_HOOK_TIMEOUT_MS);

  afterAll(async () => {
    if (ctx) {
      await ctx.stop();
      ctx = null;
    }
    await relay?.stop();
    relay = null;
  }, SHUTDOWN_TIMEOUT_MS);

  it("runs `paseo --host <offer-url> ls` over the relay and matches direct ls output", async () => {
    if (!ctx) throw new Error("test context not initialized");

    const direct = await ctx.paseo(["ls", "--json"]);
    expect(direct.exitCode, `direct ls failed: ${direct.stderr}`).toBe(0);
    const directAgents = JSON.parse(direct.stdout.trim() || "[]");
    expect(Array.isArray(directAgents)).toBe(true);

    const relay = await ctx.paseo(["ls", "--json", "--host", offerUrl], {
      timeout: 30_000,
      env: { PASEO_HOST: offerUrl },
    });
    expect(relay.exitCode, `relay ls failed: ${relay.stderr}\nstdout: ${relay.stdout}`).toBe(0);
    const relayAgents = JSON.parse(relay.stdout.trim() || "[]");
    expect(Array.isArray(relayAgents)).toBe(true);
    expect(relayAgents.length).toBe(directAgents.length);
  }, 60_000);

  it("runs status and ls when the relay handshake takes longer than 15 seconds", async () => {
    const context = ctx;
    if (!context) throw new Error("test context not initialized");

    const direct = await context.paseo(["ls", "--json"]);
    expect(direct.exitCode, direct.stderr).toBe(0);
    await withSlowRelay(relayPort, async (endpoint) => {
      const offer = await generateLocalPairingOffer({
        paseoHome: context.paseoHome,
        relayEnabled: true,
        relayEndpoint: `127.0.0.1:${relayPort}`,
        relayPublicEndpoint: endpoint,
        includeQr: false,
      });
      if (!offer.url) throw new Error("generateLocalPairingOffer returned no URL");
      const [status, agents] = await Promise.all([
        context.paseo(["--host", offer.url, "daemon", "status", "--json"], { timeout: 35_000 }),
        context.paseo(["--host", offer.url, "ls", "--json"], { timeout: 35_000 }),
      ]);
      expect(status.exitCode, status.stdout || status.stderr).toBe(0);
      expect(JSON.parse(status.stdout).connectedDaemon).toBe("reachable");
      expect(agents.exitCode, agents.stdout || agents.stderr).toBe(0);
      expect(JSON.parse(agents.stdout)).toEqual(JSON.parse(direct.stdout));
    });
  }, 45_000);
});
