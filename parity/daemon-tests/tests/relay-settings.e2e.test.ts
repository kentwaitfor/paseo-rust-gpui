// The port's own test of what happens around the relay: a client turns it on and off, the relay restarts, and a client
// changes from the direct way to the relay. Both daemons have to pass it.
import { buildRelayWebSocketUrl } from "@getpaseo/protocol/daemon-endpoints";
import { expect, test } from "vitest";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon } from "../support/daemon-program.ts";
import { LocalRelay } from "../support/local-relay.ts";
import { createRelayContext, decodeOffer } from "../support/relay-context.ts";

function overRelay(port: number, offer: { serverId: string; daemonPublicKeyB64: string }, clientId?: string) {
  return new DaemonClient({
    clientId,
    url: buildRelayWebSocketUrl({ endpoint: `127.0.0.1:${port}`, useTls: false, serverId: offer.serverId, role: "client" }),
    e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
    reconnect: { enabled: false },
  });
}

test("a client turns the relay on and off while the daemon runs", async () => {
  const relay = await LocalRelay.start();
  const settings = { enabled: false, endpoint: `127.0.0.1:${relay.port}`, useTls: false };
  const daemon = await TestDaemon.start({ config: { daemon: { relay: settings } }, env: { PASEO_RELAY_ENABLED: "" } });
  const direct = new DaemonClient({ url: daemon.url });
  try {
    await direct.connect();
    expect((await direct.getDaemonStatus()).relay).toMatchObject({ enabled: false });
    expect(await direct.getDaemonPairingOffer()).toMatchObject({ relayEnabled: false, url: "" });

    await direct.patchDaemonConfig({ relay: { enabled: true } });
    await expect.poll(async () => (await direct.getDaemonStatus()).relay).toMatchObject({ enabled: true });
    const offer = decodeOffer((await direct.getDaemonPairingOffer()).url);
    const remote = overRelay(relay.port, offer);
    const states: string[] = [];
    remote.subscribeConnectionStatus((state) => states.push(state.status));
    await remote.connect();
    await remote.ping();

    await direct.patchDaemonConfig({ relay: { enabled: false } });
    await expect.poll(() => states.at(-1), { timeout: 10_000 }).toBe("disconnected");
    await remote.close();
    await direct.ping();
    expect((await direct.getDaemonStatus()).relay).toMatchObject({ enabled: false });
  } finally {
    await direct.close();
    await daemon.close();
    await relay.stop();
  }
}, 60_000);

test("a client cannot change the relay if the start decided it", async () => {
  const { daemon, cleanup } = await createRelayContext();
  const direct = new DaemonClient({ url: daemon.url });
  try {
    await direct.connect();
    await expect(direct.patchDaemonConfig({ relay: { enabled: false } })).rejects.toThrow(/launch override/);
    expect((await direct.getDaemonStatus()).relay).toMatchObject({ enabled: true });
  } finally {
    await direct.close();
    await cleanup();
  }
}, 60_000);

test("the daemon comes back to a relay that restarted, and clients can connect again", async () => {
  const { relay, offer, cleanup } = await createRelayContext();
  let second: LocalRelay | undefined;
  try {
    const before = overRelay(relay.port, offer);
    await before.connect();
    await before.close();
    await relay.stop();
    second = await LocalRelay.start(relay.port);
    const again = async () => {
      const client = overRelay(relay.port, offer);
      try {
        await client.connect();
        await client.ping();
        return true;
      } catch {
        return false;
      } finally {
        await client.close();
      }
    };
    await expect.poll(again, { timeout: 40_000, interval: 500 }).toBe(true);
  } finally {
    await cleanup();
    await second?.stop();
  }
}, 90_000);

test("a client that changes to the relay goes on in the same session", async () => {
  const { relay, daemon, offer, cleanup } = await createRelayContext();
  const direct = new DaemonClient({ url: daemon.url, clientId: "cid_moves_to_relay", reconnect: { enabled: false } });
  const remote = overRelay(relay.port, offer, "cid_moves_to_relay");
  try {
    await direct.connect();
    const agent = await direct.createAgent({ provider: "codex", cwd: daemon.workDir });
    await direct.close();
    await remote.connect();
    expect((await remote.fetchAgents()).entries.map((entry) => entry.agent.id)).toEqual([agent.id]);
    expect(await remote.getDaemonPairingOffer()).toMatchObject({ relayEnabled: true });
  } finally {
    await remote.close();
    await direct.close();
    await cleanup();
  }
}, 60_000);
