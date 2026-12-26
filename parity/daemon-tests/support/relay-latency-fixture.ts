// Runs in a network namespace that relay-transport.latency.e2e.test.ts makes. A real client reaches a daemon through a
// small relay whose name has two addresses, one of which answers nobody.
import "./own-environment.ts";
import assert from "node:assert/strict";
import { once } from "node:events";
import { buildRelayWebSocketUrl } from "@getpaseo/protocol/daemon-endpoints";
import { type WebSocket, WebSocketServer } from "ws";
import { DaemonClient } from "./daemon-client.ts";
import { TestDaemon } from "./daemon-program.ts";
import { decodeOffer } from "./relay-context.ts";

const order = process.argv[2];
assert.ok(order === "ipv4first" || order === "ipv6first");

const relay = new WebSocketServer({ host: "127.0.0.1", port: 0 });
await once(relay, "listening");
const address = relay.address();
assert.ok(address && typeof address !== "string");

/** Each connection in the order in which it came. */
const connections: string[] = [];
let control: WebSocket | undefined;
let client: WebSocket | undefined;
/** What the client sent before the daemon had its connection for it. */
const early: Buffer[] = [];

relay.on("connection", (socket, request) => {
  const { searchParams } = new URL(request.url!, "http://relay-latency.test");
  if (searchParams.get("role") === "client") {
    connections.push("client");
    client = socket;
    socket.on("message", (data) => early.push(data as Buffer));
    control?.send(JSON.stringify({ type: "sync", connectionIds: ["latency-client"] }));
  } else if (searchParams.has("connectionId")) {
    connections.push("data");
    assert.ok(client);
    client.removeAllListeners("message");
    for (const data of early.splice(0)) socket.send(String(data));
    client.on("message", (data, isBinary) => socket.send(data, { binary: isBinary }));
    socket.on("message", (data, isBinary) => client?.send(data, { binary: isBinary }));
  } else {
    connections.push("control");
    control = socket;
    socket.send(JSON.stringify({ type: "sync", connectionIds: [] }));
  }
});

const daemon = await TestDaemon.start({
  original: !process.env.PARITY_DAEMON,
  env: {
    // The original as in Paseo's test: the usual time for one address, and the order of the addresses.
    NODE_OPTIONS: `--network-family-autoselection-attempt-timeout=250 --dns-result-order=${order}`,
    PASEO_RELAY_ENABLED: "1",
    PASEO_RELAY_ENDPOINT: `relay-latency.test:${address.port}`,
    PASEO_RELAY_USE_TLS: "false",
    PASEO_RELAY_PUBLIC_USE_TLS: "false",
  },
});
const direct = new DaemonClient({ url: daemon.url });
let remote: DaemonClient | undefined;
try {
  await direct.connect();
  const offer = decodeOffer((await direct.getDaemonPairingOffer()).url);
  const until = Date.now() + 8_000;
  while (!control && Date.now() < until) await new Promise((resolve) => setTimeout(resolve, 20));
  assert.ok(control, `no connection to the relay:\n${daemon.log()}`);
  remote = new DaemonClient({
    url: buildRelayWebSocketUrl({
      endpoint: `127.0.0.1:${address.port}`,
      useTls: false,
      serverId: offer.serverId,
      role: "client",
    }),
    e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
    reconnect: { enabled: false },
  });
  await remote.connect();
  await remote.ping();
  // None had to be tried a second time.
  assert.deepEqual(connections, ["control", "client", "data"], daemon.log());
  console.log("relay data round trip passed");
} finally {
  await remote?.close();
  await direct.close();
  await daemon.close();
  for (const socket of relay.clients) socket.terminate();
  relay.close();
}
