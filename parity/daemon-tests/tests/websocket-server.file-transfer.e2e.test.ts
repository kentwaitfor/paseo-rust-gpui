// After Paseo 0.22.4, packages/server/src/server/websocket-server.file-transfer.e2e.test.ts.
// The overflow test saves its two large timelines before the daemon starts. Paseo then reads in the log why the daemon
// closed the socket. A log is not part of what the port has to match, so here the closed socket and a healthy daemon count.
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, expect, test } from "vitest";
import { WebSocket, type RawData } from "ws";
import {
  decodeFileTransferFrame,
  FileTransferOpcode,
} from "@getpaseo/protocol/binary-frames/index";
import { WSOutboundMessageSchema, type WSOutboundMessage } from "@getpaseo/protocol/messages";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon } from "../support/daemon-program.ts";
import { createContextWithTimelines, type SeededContext } from "../support/saved-timeline.ts";

const TEST_TIMEOUT_MS = 30_000;
const FILE_SIZE = 8 * 1024 * 1024 + 123;

let daemon: TestDaemon | undefined;
let seeded: SeededContext | undefined;
const temporaryDirectories: string[] = [];
const sockets: WebSocket[] = [];

afterEach(async () => {
  for (const socket of sockets.splice(0)) socket.terminate();
  await daemon?.close();
  daemon = undefined;
  await seeded?.cleanup();
  seeded = undefined;
  for (const directory of temporaryDirectories.splice(0)) {
    rmSync(directory, { recursive: true, force: true });
  }
});

test(
  "a large file stays ordered, source-scoped, and does not block another socket",
  async () => {
    const cwd = mkdtempSync(join(tmpdir(), "paseo-large-file-transfer-"));
    temporaryDirectories.push(cwd);
    const expected = Buffer.alloc(FILE_SIZE);
    for (let index = 0; index < expected.length; index += 1) expected[index] = index % 251;
    writeFileSync(join(cwd, "large.bin"), expected);

    daemon = await TestDaemon.start();
    const source = await connectSocket(daemon.port, "shared-file-client");
    const unrelated = await connectSocket(daemon.port, "shared-file-client");
    sockets.push(source, unrelated);

    let unrelatedBinaryFrames = 0;
    unrelated.on("message", (_data, isBinary) => {
      if (isBinary) unrelatedBinaryFrames += 1;
    });

    const transfer = receiveFileTransfer(source, "req-large-file");
    source.send(
      JSON.stringify({
        type: "session",
        message: {
          type: "file_explorer_request",
          cwd,
          path: "large.bin",
          mode: "file",
          acceptBinary: true,
          requestId: "req-large-file",
        },
      }),
    );

    await sendAndWait(
      unrelated,
      {
        type: "session",
        message: { type: "ping", requestId: "req-unrelated", clientSentAt: 1 },
      },
      (message) =>
        message.type === "session" &&
        message.message.type === "pong" &&
        message.message.payload.requestId === "req-unrelated",
    );

    const frames = await transfer;
    const chunks = frames.flatMap((frame) =>
      frame.opcode === FileTransferOpcode.FileChunk ? [frame.payload] : [],
    );
    expect(frames[0]?.opcode).toBe(FileTransferOpcode.FileBegin);
    expect(frames.at(-1)?.opcode).toBe(FileTransferOpcode.FileEnd);
    expect(chunks.length).toBeGreaterThan(1);
    expect(chunks.every((chunk) => chunk.byteLength <= 256 * 1024)).toBe(true);
    expect(Buffer.compare(Buffer.concat(chunks.map((chunk) => Buffer.from(chunk))), expected)).toBe(
      0,
    );
    expect(source.readyState).toBe(WebSocket.OPEN);
    expect(unrelated.readyState).toBe(WebSocket.OPEN);
    expect(unrelatedBinaryFrames).toBe(0);
  },
  TEST_TIMEOUT_MS,
);

async function connectSocket(
  port: number,
  clientId: string,
  capabilities?: Record<string, unknown>,
): Promise<WebSocket> {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`);
  await new Promise<void>((resolve, reject) => {
    socket.once("open", resolve);
    socket.once("error", reject);
  });
  await sendAndWait(
    socket,
    { type: "hello", clientId, clientType: "browser", protocolVersion: 1, capabilities },
    (message) =>
      message.type === "session" &&
      message.message.type === "status" &&
      message.message.payload.status === "server_info",
  );
  return socket;
}

function receiveFileTransfer(source: WebSocket, requestId: string) {
  return new Promise<NonNullable<ReturnType<typeof decodeFileTransferFrame>>[]>(
    (resolve, reject) => {
      const frames: NonNullable<ReturnType<typeof decodeFileTransferFrame>>[] = [];
      const timeout = setTimeout(() => {
        cleanup();
        reject(new Error("Timed out waiting for file transfer"));
      }, TEST_TIMEOUT_MS);
      const onMessage = (data: RawData, isBinary: boolean) => {
        if (!isBinary) return;
        const frame = decodeFileTransferFrame(new Uint8Array(data as Buffer));
        if (!frame || frame.requestId !== requestId) return;
        frames.push(frame);
        if (frame.opcode === FileTransferOpcode.FileEnd) {
          cleanup();
          resolve(frames);
        }
      };
      const onClose = () => {
        cleanup();
        reject(new Error("Socket closed during file transfer"));
      };
      const cleanup = () => {
        clearTimeout(timeout);
        source.off("message", onMessage);
        source.off("close", onClose);
      };
      source.on("message", onMessage);
      source.on("close", onClose);
    },
  );
}

function sendAndWait(
  socket: WebSocket,
  message: unknown,
  matches: (message: WSOutboundMessage) => boolean,
): Promise<WSOutboundMessage> {
  const response = new Promise<WSOutboundMessage>((resolve, reject) => {
    const timeout = setTimeout(() => {
      cleanup();
      reject(new Error("Timed out waiting for WebSocket message"));
    }, TEST_TIMEOUT_MS);
    const onMessage = (data: RawData, isBinary: boolean) => {
      if (isBinary) return;
      const parsed = WSOutboundMessageSchema.safeParse(JSON.parse(data.toString()));
      if (!parsed.success || !matches(parsed.data)) return;
      cleanup();
      resolve(parsed.data);
    };
    const cleanup = () => {
      clearTimeout(timeout);
      socket.off("message", onMessage);
    };
    socket.on("message", onMessage);
  });
  socket.send(JSON.stringify(message));
  return response;
}

test("an awaited timeline framing overflow closes the actual daemon socket", async () => {
  const text = "x".repeat(240 * 1024);
  seeded = await createContextWithTimelines(
    [350, 90].map((rows) => Array.from({ length: rows }, () => ({ type: "user_message", text }))),
  );
  const { port, url } = seeded.daemon;
  const source = await connectSocket(port, "framing-overflow", {
    binary_chunking_v1: true,
  });
  sockets.push(source);
  const closed = new Promise<void>((resolve) => source.once("close", () => resolve()));
  const firstChunk = new Promise<void>((resolve) => {
    const listener = (data: RawData, binary: boolean) => {
      if (!binary || (data as Buffer)[0] !== 0x31) return;
      source.off("message", listener);
      source.pause();
      resolve();
    };
    source.on("message", listener);
  });
  const fetch = (agentId: string, requestId: string) =>
    source.send(
      JSON.stringify({
        type: "session",
        message: {
          type: "fetch_agent_timeline_request",
          requestId,
          agentId,
          direction: "tail",
          projection: "canonical",
          limit: 0,
        },
      }),
    );
  fetch(seeded.agentIds[0], "first");
  await firstChunk;
  fetch(seeded.agentIds[1], "overflow");
  // The daemon writes nothing more to this socket, so only its other clients can show that it got the request.
  await seeded.client.fetchAgents();
  source.resume();
  await closed;
  const other = new DaemonClient({ url });
  await other.connect();
  await other.ping();
  await other.close();
}, 60000);

test("malformed chunk metadata closes the daemon socket with a protocol error", async () => {
  daemon = await TestDaemon.start();
  const source = await connectSocket(daemon.port, "invalid-framing", { binary_chunking_v1: true });
  sockets.push(source);
  const closed = new Promise<number>((resolve) => source.once("close", (code) => resolve(code)));
  source.send(new Uint8Array([0x31, 2, 0, 3, 65]));
  expect(await closed).toBe(1002);
});
