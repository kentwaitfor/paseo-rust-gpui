// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/relay-transport.e2e.test.ts. The daemon is a program here, and
// Codex's stand-in takes the place of the made-up agents inside Paseo's test. What Paseo's test reads in the daemon's log
// is seen on the line itself, because the log is not the same in both daemons.
//
// The port speaks only the newer encryption, also if `requireProtectedSecurity` is `false`. The maintainer decided that.
// So clients use the newer one here, except where a test is about refusing the older one. The test of an unsupported key
// is about the older one, and `crates/paseo-relay` has it for the newer one. The test of connected hosts belongs to a
// later phase.
import { createHostClient } from "@getpaseo/client/node";
import { createPaseoApi } from "@getpaseo/client";
import { DaemonClient as HostClient, getDaemonAuthFailureReason } from "@getpaseo/client/internal/daemon-client";
import { buildRelayWebSocketUrl } from "@getpaseo/protocol/daemon-endpoints";
import { WSOutboundMessageSchema } from "@getpaseo/protocol/messages";
import { createClientChannel, openClientSecureChannel, type SecureChannel, type Transport } from "@getpaseo/relay/e2ee";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { connect, createServer, type AddressInfo, type Socket } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, test } from "vitest";
import { WebSocket } from "ws";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createRelayContext, decodeOffer, useRelay } from "../../support/relay-context.ts";
import { createContextWithTimelines } from "../../support/saved-timeline.ts";
import { LocalRelay } from "../../support/local-relay.ts";

/** Paseo's FILE_EXPLORER_STREAM_CHUNK_BYTES. */
const FILE_CHUNK = 256 * 1024;
const PASSWORD = "relay-password";

function relayUrl(port: number, serverId: string): string {
  return buildRelayWebSocketUrl({ endpoint: `127.0.0.1:${port}`, useTls: false, serverId, role: "client" });
}

/** Paseo's test sends one picture. A real provider takes none above 4.5 MB, so there are several of the same size here. */
function pictures(length: number): { data: string; mimeType: string }[] {
  const largest = 4 * 1024 * 1024;
  return Array.from({ length: Math.ceil(length / largest) }, (_, index) => ({
    data: "A".repeat(Math.min(largest, length - index * largest)),
    mimeType: "image/png",
  }));
}

async function withTimeout<T>(work: Promise<T>, limit: number, what: string): Promise<T> {
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(`Timed out: ${what}`)), limit);
  });
  return Promise.race([work, late]).finally(() => clearTimeout(timer));
}

/**
 * An updated relay client: the shared secure channel over a raw relay socket.
 * Resolves once the daemon answers the app hello with server_info.
 */
async function openUpdatedRelayClient(args: {
  relayPort: number;
  serverId: string;
  daemonPublicKeyB64: string;
  clientId: string;
  minimumMode?: "protected";
}): Promise<{
  channel: SecureChannel;
  serverInfo: { features?: Record<string, unknown> };
  messages: unknown[];
  wireOutbound: Array<{ isBinary: boolean; byteLength: number }>;
  wireInbound: Array<{ isBinary: boolean; text: string | null }>;
  retryHello: () => void;
  waitFor: (predicate: (message: unknown) => boolean) => Promise<unknown>;
  close: () => void;
}> {
  const ws = new WebSocket(
    buildRelayWebSocketUrl({
      endpoint: `127.0.0.1:${args.relayPort}`,
      useTls: false,
      serverId: args.serverId,
      role: "client",
    }),
  );
  const wireOutbound: Array<{ isBinary: boolean; byteLength: number }> = [];
  const wireInbound: Array<{ isBinary: boolean; text: string | null }> = [];
  let helloText: string | undefined;
  const transport: Transport = {
    send: (data) => {
      if (typeof data === "string") helloText ??= data;
      wireOutbound.push({
        isBinary: typeof data !== "string",
        byteLength: typeof data === "string" ? Buffer.byteLength(data, "utf8") : data.byteLength,
      });
      ws.send(data);
    },
    close: (code?: number, reason?: string) => ws.close(code, reason),
    onmessage: null,
    onclose: null,
    onerror: null,
  };
  ws.on("message", (data, isBinary) => {
    const buffer = Array.isArray(data) ? Buffer.concat(data) : Buffer.from(data as Buffer);
    const text = isBinary ? null : buffer.toString("utf8");
    wireInbound.push({ isBinary, text });
    transport.onmessage?.({
      data: text ?? buffer.buffer.slice(buffer.byteOffset, buffer.byteOffset + buffer.byteLength),
      isBinary,
    });
  });
  ws.on("close", (code, reason) => transport.onclose?.(code, reason.toString()));
  ws.on("error", (error) => transport.onerror?.(error));
  await once(ws, "open");

  const messages: unknown[] = [];
  const waiters: Array<{
    predicate: (message: unknown) => boolean;
    resolve: (m: unknown) => void;
  }> = [];
  const deliver = (message: unknown) => {
    messages.push(message);
    for (const waiter of waiters.slice()) {
      if (!waiter.predicate(message)) continue;
      waiters.splice(waiters.indexOf(waiter), 1);
      waiter.resolve(message);
    }
  };
  const waitFor = (predicate: (message: unknown) => boolean) =>
    withTimeout(
      new Promise<unknown>((resolve) => {
        const existing = messages.find(predicate);
        if (existing !== undefined) resolve(existing);
        else waiters.push({ predicate, resolve });
      }),
      20_000,
      "relay client message",
    );
  const isServerInfo = (message: unknown) => {
    const parsed = WSOutboundMessageSchema.safeParse(message);
    return (
      parsed.success &&
      parsed.data.type === "session" &&
      parsed.data.message.type === "status" &&
      parsed.data.message.payload?.status === "server_info"
    );
  };

  const channel = await openClientSecureChannel(transport, {
    daemonPublicKeyB64: args.daemonPublicKeyB64,
    ...(args.minimumMode ? { minimumMode: args.minimumMode } : {}),
    events: {
      onmessage: (data) => {
        if (typeof data === "string") deliver(JSON.parse(data));
      },
    },
  });
  await channel.send(
    JSON.stringify({
      type: "hello",
      clientId: args.clientId,
      clientType: "cli",
      protocolVersion: 1,
    }),
  );
  const serverInfoMessage = (await waitFor(isServerInfo)) as {
    message: { payload: { features?: Record<string, unknown> } };
  };
  return {
    channel,
    serverInfo: serverInfoMessage.message.payload,
    messages,
    wireOutbound,
    wireInbound,
    retryHello: () => {
      if (helloText === undefined) throw new Error("Missing relay handshake hello");
      transport.send(helloText);
    },
    waitFor,
    close: () => ws.close(),
  };
}

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

const isPong = (message: unknown) => (message as { type?: string }).type === "pong";

/** A port in front of the relay that notes each connection, and the pings and pongs on it. */
async function watchedLine(relayPort: number) {
  const seen = { connections: 0, pings: 0, pongs: 0 };
  const sockets = new Set<Socket>();
  const server = createServer((source) => {
    seen.connections += 1;
    const target = connect(relayPort, "127.0.0.1");
    sockets.add(source).add(target);
    // Each is a small frame that is sent alone while nobody uses the line.
    source.on("data", (part) => (seen.pings += Number(part[0] === 0x89)));
    target.on("data", (part) => (seen.pongs += Number(part[0] === 0x8a)));
    for (const [one, other] of [[source, target], [target, source]] as const) {
      one.on("error", () => other.destroy()).on("close", () => other.destroy());
      one.pipe(other);
    }
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return {
    seen,
    port: (server.address() as AddressInfo).port,
    close: async () => {
      for (const socket of sockets) socket.destroy();
      server.close();
      await once(server, "close");
    },
  };
}

describe("Relay transport (E2EE) - daemon E2E", () => {
  test("password-protected daemon refuses a relay client without the password", async () => {
    const { relay, offer, cleanup } = await createRelayContext({ env: { PASEO_PASSWORD: PASSWORD } });
    const clients: HostClient[] = [];
    try {
      const connectOverRelay = (password?: string): Promise<void> => {
        const connection = new URL(`relay://127.0.0.1:${relay.port}/${offer.serverId}`);
        connection.searchParams.set("key", offer.daemonPublicKeyB64);
        if (password) connection.searchParams.set("password", password);
        const client = createHostClient(connection.toString(), {
          clientId: crypto.randomUUID(),
          reconnect: { enabled: false },
        });
        clients.push(client);
        return client.connect();
      };

      // The pairing offer alone must not grant access to a password-protected daemon.
      const rejection = await connectOverRelay().then(
        () => null,
        (error: unknown) => error,
      );
      expect(getDaemonAuthFailureReason(rejection)).toBe("password_required");
      await expect(connectOverRelay("wrong-password")).rejects.toThrow("Incorrect password");

      await connectOverRelay(PASSWORD);
      expect((await createPaseoApi(clients.at(-1)!).workspaces.list()).entries).toEqual([]);
    } finally {
      await Promise.all(clients.map((client) => client.close()));
      await cleanup();
    }
  }, 90_000);

  test.each([true, false])(
    "large messages cross the relay with unpaced upload admission preserved (supportsDrain=%s)",
    async (supportsDrain) => {
      const { relay, daemon, offer, cleanup } = await createRelayContext();
      const client = new HostClient({
        clientId: "paced-relay-regression",
        webSocketFactory: Object.assign((url: string) => new WebSocket(url) as never, { supportsDrain }),
        url: relayUrl(relay.port, offer.serverId),
        e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
        reconnect: { baseDelayMs: 100, maxDelayMs: 100 },
      });
      try {
        await client.connect();
        const statuses: string[] = [];
        client.subscribeConnectionStatus((state) => statuses.push(state.status));
        const agentWith = (length: number) => ({
          provider: "codex",
          cwd: daemon.workDir,
          initialPrompt: "Describe these screens.",
          images: pictures(length),
        });
        const source = { kind: "directory" as const, path: daemon.workDir };
        for (const imageMiB of [30, 61]) {
          const agent = agentWith(4 * Math.ceil((imageMiB * 1024 * 1024) / 3));
          const creation = client.createWorkspace({ source, agent });
          if (supportsDrain) await withTimeout(creation, 30_000, "Chunked workspace creation did not settle");
          else await expect(creation).rejects.toThrow(/too large.*32\.0 MiB/);
        }
        expect((await client.fetchAgents()).entries).toHaveLength(supportsDrain ? 2 : 0);
        await expect(client.createWorkspace({ source, agent: agentWith(101 * 1024 * 1024) })).rejects.toThrow(
          /too large.*100\.0 MiB/,
        );
        expect((await client.fetchAgents()).entries).toHaveLength(supportsDrain ? 2 : 0);
        const agent = await client.createAgent({ provider: "codex", cwd: daemon.workDir });
        const attachment = client.sendMessage(agent.id, "Describe these screens.", {
          images: pictures(40 * 1024 * 1024),
        });
        if (supportsDrain) await attachment;
        else await expect(attachment).rejects.toThrow(/too large.*32\.0 MiB/);
        await expect(
          client.sendMessage(agent.id, "Describe these screens.", {
            images: pictures(101 * 1024 * 1024),
          }),
        ).rejects.toThrow(/too large.*100\.0 MiB/);
        await client.sendMessage(agent.id, "A small follow-up still works.");
        expect((await client.fetchAgents()).entries).toHaveLength(supportsDrain ? 3 : 1);
        await client.ping();
        expect(statuses).toEqual(["connected"]);
      } finally {
        await client.close();
        await cleanup();
      }
    },
    120_000,
  );

  // The end of the test above. The daemon has to start again to get such a timeline, so it is a test of its own.
  test.each([true, false])(
    "a timeline above the relay's frame limit arrives whole (supportsDrain=%s)",
    async (supportsDrain) => {
      const relay = await LocalRelay.start();
      // Respect the per-item content budget while exceeding the relay frame limit.
      const text = "x".repeat(240 * 1024);
      const timeline = Array.from({ length: 220 }, () => ({ type: "user_message" as const, text }));
      try {
        const ctx = await createContextWithTimelines([timeline], { env: useRelay(relay.port) });
        const offer = decodeOffer((await ctx.client.getDaemonPairingOffer()).url);
        const client = new HostClient({
          clientId: "paced-relay-regression",
          webSocketFactory: Object.assign((url: string) => new WebSocket(url) as never, { supportsDrain }),
          url: relayUrl(relay.port, offer.serverId),
          e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
          reconnect: { baseDelayMs: 100, maxDelayMs: 100 },
        });
        try {
          await client.connect();
          const statuses: string[] = [];
          client.subscribeConnectionStatus((state) => statuses.push(state.status));
          const fetched = await client.fetchAgentTimeline(ctx.agentIds[0], {
            projection: "canonical",
            limit: 0,
            timeout: 30_000,
          });
          const delivered = fetched.entries.filter(
            (row) => row.item.type === "user_message" && row.item.text === text,
          );
          expect(delivered).toHaveLength(220);
          expect(delivered.length * Buffer.byteLength(text)).toBeGreaterThan(50 * 1024 * 1024);
          await client.ping();
          expect(statuses).toEqual(["connected"]);
        } finally {
          await client.close();
          await ctx.cleanup();
        }
      } finally {
        await relay.stop();
      }
    },
    120_000,
  );

  test("multi-photo >24 MiB batch crosses encrypted relay via file.upload.request with supportsDrain=false", async () => {
    const { relay, daemon, offer, cleanup } = await createRelayContext();
    let maxOutboundFrameBytes = 0;
    const watched = (url: string) => {
      const ws = new WebSocket(url);
      const send = ws.send.bind(ws) as (...args: unknown[]) => void;
      ws.send = ((data: string | ArrayBuffer | ArrayBufferView, ...rest: unknown[]) => {
        const length = typeof data === "string" ? Buffer.byteLength(data, "utf8") : data.byteLength;
        maxOutboundFrameBytes = Math.max(maxOutboundFrameBytes, length);
        send(data, ...rest);
      }) as WebSocket["send"];
      return ws as never;
    };
    const client = new HostClient({
      clientId: "uploaded-images-relay-mobile",
      webSocketFactory: Object.assign(watched, { supportsDrain: false }),
      url: relayUrl(relay.port, offer.serverId),
      e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
      reconnect: { baseDelayMs: 100, maxDelayMs: 100 },
    });
    try {
      await client.connect();
      const statuses: string[] = [];
      client.subscribeConnectionStatus((state) => statuses.push(state.status));

      const agent = await client.createAgent({ provider: "codex", cwd: daemon.workDir });

      // 13 photos × 2 MiB = 26 MiB (> 24 MiB) uploaded sequentially over encrypted relay
      const photoCount = 13;
      const photoSize = 2 * 1024 * 1024;
      const uploadedImageAttachments = [];
      for (let index = 0; index < photoCount; index += 1) {
        const bytes = new Uint8Array(photoSize);
        bytes.fill((index + 17) & 0xff);
        bytes[0] = 0xff;
        bytes[1] = 0xd8;
        bytes[photoSize - 1] = index;

        const upload = await client.uploadFile({
          fileName: `relay-photo-${index + 1}.jpg`,
          mimeType: "image/jpeg",
          bytes,
        });
        expect(upload.error).toBeNull();
        expect(upload.file).not.toBeNull();
        uploadedImageAttachments.push({ ...upload.file!, role: "image" as const });
      }

      await client.sendMessage(agent.id, "Check all 13 relay photos", {
        messageId: "relay-batch-13",
        attachments: uploadedImageAttachments,
      });

      // Every frame stayed tiny (well under 16 MiB OkHttp and 32 MiB relay caps).
      expect(maxOutboundFrameBytes).toBeLessThan(256 * 1024);

      // Connection never dropped or reconnected.
      await client.ping();
      expect(statuses).toEqual(["connected"]);

      const timeline = await client.fetchAgentTimeline(agent.id, { projection: "canonical" });
      const userRow = timeline.entries.find(
        (entry) => entry.item.type === "user_message" && entry.item.clientMessageId === "relay-batch-13",
      );
      expect(userRow?.item.type).toBe("user_message");
      if (userRow?.item.type === "user_message") {
        expect(userRow.item.images).toHaveLength(photoCount);
      }
    } finally {
      await client.close();
      await cleanup();
    }
  }, 120_000);

  test("daemon connects to relay and client ping/pong works through relay when protected security is opted out", async () => {
    const config = { daemon: { relay: { requireProtectedSecurity: false } } };
    const { relay, offer, cleanup } = await createRelayContext({ config });
    try {
      expect(offer.minimumSecurityMode).toBeUndefined();
      const client = await openUpdatedRelayClient({
        relayPort: relay.port,
        serverId: offer.serverId,
        daemonPublicKeyB64: offer.daemonPublicKeyB64,
        clientId: "cid_test_opted_out",
      });
      try {
        await client.channel.send(JSON.stringify({ type: "ping" }));
        expect(await client.waitFor(isPong)).toEqual({ type: "pong" });
      } finally {
        client.close();
      }
    } finally {
      await cleanup();
    }
  }, 90_000);

  test("updated client negotiates protected endpoint security through the relay", async () => {
    const { relay, offer, cleanup } = await createRelayContext();
    try {
      const client = await openUpdatedRelayClient({
        relayPort: relay.port,
        serverId: offer.serverId,
        daemonPublicKeyB64: offer.daemonPublicKeyB64,
        clientId: "cid_relay_protected_client",
      });
      try {
        expect(client.channel.securityMode()).toBe("protected");
        expect(client.serverInfo.features?.relayProtectedSecurity).toBe(true);

        const pingPayload = JSON.stringify({ type: "ping" });
        const inboundBeforeRetry = client.wireInbound.length;
        client.retryHello();
        const outboundBeforePing = client.wireOutbound.length;
        await client.channel.send(pingPayload);
        expect(await client.waitFor(isPong)).toEqual({ type: "pong" });
        // Handshake frames (e2ee_hello / e2ee_ready) are text; every protected
        // application JSON frame (hello, server_info, ping, pong) crosses as binary.
        expect(client.wireOutbound[0]?.isBinary).toBe(false);
        const readyText = client.wireInbound[0]?.text;
        if (readyText == null) throw new Error("Missing text relay handshake ready");
        expect(JSON.parse(readyText)).toMatchObject({ type: "e2ee_ready" });
        expect(client.wireInbound.slice(inboundBeforeRetry)).toContainEqual({ isBinary: false, text: readyText });
        const pingWire = client.wireOutbound[outboundBeforePing];
        expect(pingWire?.isBinary).toBe(true);
        expect(pingWire?.byteLength).toBe(client.channel.outboundWireByteLength(pingPayload));
        const applicationFrames = client.wireInbound.filter((frame) => frame.text !== readyText);
        expect(applicationFrames.length).toBeGreaterThanOrEqual(2);
        expect(applicationFrames.every((frame) => frame.isBinary)).toBe(true);
      } finally {
        client.close();
      }
    } finally {
      await cleanup();
    }
  }, 90_000);

  test("daemon defaults to requiring protected security: rejects a legacy relay client and admits an updated one", async () => {
    const { relay, offer, cleanup } = await createRelayContext();
    try {
      expect(offer.minimumSecurityMode).toBe("protected");
      const { serverId, daemonPublicKeyB64 } = offer;

      // A client that only speaks the legacy construction is refused before admission.
      const legacyWs = new WebSocket(relayUrl(relay.port, serverId));
      const legacyTransport: Transport = {
        send: (data) => legacyWs.send(data),
        close: (code?: number, reason?: string) => legacyWs.close(code, reason),
        onmessage: null,
        onclose: null,
        onerror: null,
      };
      legacyWs.on("message", (data: Buffer, isBinary) => {
        const bytes = data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength) as ArrayBuffer;
        legacyTransport.onmessage?.({ data: isBinary ? bytes : data.toString("utf8"), isBinary });
      });
      const legacyClosed = new Promise<{ code: number; reason: string }>((resolve) => {
        legacyWs.on("close", (code, reason) => resolve({ code, reason: reason.toString() }));
      });
      await once(legacyWs, "open");
      const legacyMessages: unknown[] = [];
      void createClientChannel(legacyTransport, daemonPublicKeyB64, {
        onmessage: (data) => legacyMessages.push(data),
      }).catch(() => undefined);
      const closed = await withTimeout(legacyClosed, 20_000, "legacy client close");
      expect(closed.code).not.toBe(1000);
      expect(legacyMessages).toEqual([]);

      // An updated client pinned by the offer is admitted in protected mode.
      const client = await openUpdatedRelayClient({
        relayPort: relay.port,
        serverId,
        daemonPublicKeyB64,
        clientId: "cid_relay_protected_required",
        minimumMode: offer.minimumSecurityMode,
      });
      try {
        expect(client.channel.securityMode()).toBe("protected");
        expect(client.serverInfo.features?.relayProtectedSecurity).toBe(true);
      } finally {
        client.close();
      }
    } finally {
      await cleanup();
    }
  }, 90_000);

  test("daemon keeps relay socket open while idle (no handshake timeout loop)", async () => {
    let line: Awaited<ReturnType<typeof watchedLine>> | undefined;
    const { relay, offer, cleanup } = await createRelayContext({}, async (port) => {
      line = await watchedLine(port);
      return line.port;
    });
    try {
      // Previously, the daemon would time out waiting for `hello` and reconnect every ~10s.
      // Wait long enough to catch that regression.
      await new Promise((resolve) => setTimeout(resolve, 12_000));

      expect(line!.seen.connections).toBe(1);
      // Protocol pings (RFC 6455 control frames) are answered at the relay's edge. After 12s, the keepalive interval
      // (10s) must have fired at least once and received a pong.
      expect(line!.seen.pings).toBeGreaterThan(0);
      expect(line!.seen.pongs).toBeGreaterThan(0);
      // A JSON {type:"ping"} would wake the relay, which writes this then.
      expect(relay.log()).not.toContain("legacy_json_ping_received");

      const client = await openUpdatedRelayClient({
        relayPort: relay.port,
        serverId: offer.serverId,
        daemonPublicKeyB64: offer.daemonPublicKeyB64,
        clientId: "cid_test_idle",
      });
      try {
        await client.channel.send(JSON.stringify({ type: "ping" }));
        expect(await client.waitFor(isPong)).toEqual({ type: "pong" });
      } finally {
        client.close();
      }
    } finally {
      await cleanup();
      await line?.close();
    }
  }, 90_000);

  test("reads a workspace file over the E2EE relay session byte-for-byte", async () => {
    const { relay, offer, cleanup } = await createRelayContext();
    const workspaceDir = await mkdtemp(path.join(await realpath(tmpdir()), "paseo-relay-download-"));
    const fileName = "rapport données.bin";
    const source = randomBytes(4 * FILE_CHUNK + 123);
    const client = new DaemonClient({
      url: relayUrl(relay.port, offer.serverId),
      clientType: "cli",
      connectTimeoutMs: 30_000,
      e2ee: { enabled: true, daemonPublicKeyB64: offer.daemonPublicKeyB64 },
      reconnect: { enabled: false },
    });
    try {
      await writeFile(path.join(workspaceDir, fileName), source);
      await client.connect();

      const result = await client.readFile(workspaceDir, fileName, undefined, undefined, 0);

      expect(result.size).toBe(source.byteLength);
      expect(result.bytes.byteLength).toBe(source.byteLength);
      expect(sha256(result.bytes)).toBe(sha256(source));
    } finally {
      await client.close().catch(() => undefined);
      await cleanup();
      await rm(workspaceDir, { recursive: true, force: true });
    }
  }, 90_000);
});
