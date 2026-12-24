import { once } from "node:events";
import type { AddressInfo } from "node:net";
import { WebSocket, WebSocketServer } from "ws";
import type { Frame } from "./frames.ts";

/** Sits between clients and the daemon, passes everything through and writes it down. */
export class Recorder {
  readonly frames: Frame[] = [];
  readonly #started = Date.now();
  readonly #server: WebSocketServer;
  readonly #clients = new Set<WebSocket>();
  #connections = 0;

  private constructor(server: WebSocketServer, daemonPort: number) {
    this.#server = server;
    server.on("connection", (client, request) => {
      this.#relay(client, `ws://127.0.0.1:${daemonPort}${request.url ?? "/ws"}`);
    });
  }

  static async start(daemonPort: number): Promise<Recorder> {
    const server = new WebSocketServer({ port: 0, host: "127.0.0.1" });
    await once(server, "listening");
    return new Recorder(server, daemonPort);
  }

  get url(): string {
    return `ws://127.0.0.1:${(this.#server.address() as AddressInfo).port}/ws`;
  }

  /** Cuts every connection without a goodbye, as a lost network does. */
  dropConnections(): void {
    for (const client of this.#clients) client.terminate();
  }

  async close(): Promise<void> {
    this.dropConnections();
    this.#server.close();
    await once(this.#server, "close");
  }

  #relay(client: WebSocket, daemonUrl: string): void {
    const conn = ++this.#connections;
    const daemon = new WebSocket(daemonUrl);
    const waiting: Array<{ data: Buffer; binary: boolean }> = [];
    let closed = false;
    const write = (kind: Frame["kind"], dir: Frame["dir"], data: unknown) =>
      this.frames.push({ ms: Date.now() - this.#started, conn, kind, dir, data });
    const writeMessage = (dir: Frame["dir"], data: Buffer, binary: boolean) =>
      write(
        binary ? "binary" : "text",
        dir,
        binary ? data.toString("base64") : JSON.parse(data.toString("utf8")),
      );

    this.#clients.add(client);
    write("open", "client", null);

    client.on("message", (data: Buffer, binary) => {
      writeMessage("client", data, binary);
      if (daemon.readyState === WebSocket.OPEN) daemon.send(data, { binary });
      else waiting.push({ data, binary });
    });
    daemon.on("open", () => {
      for (const { data, binary } of waiting.splice(0)) daemon.send(data, { binary });
    });
    daemon.on("message", (data: Buffer, binary) => {
      // After a cut the client can no longer see this, so it is not part of the recording.
      if (closed) return;
      writeMessage("daemon", data, binary);
      client.send(data, { binary });
    });
    daemon.on("close", (code, reason) => {
      if (closed) return;
      closed = true;
      write("close", "daemon", { code, reason: reason.toString("utf8") });
      const sendable = code === 1000 || (code >= 3000 && code <= 4999) || (code >= 1007 && code <= 1014);
      if (sendable) client.close(code, reason);
      else client.terminate();
    });
    client.on("close", () => {
      this.#clients.delete(client);
      if (!closed) {
        closed = true;
        write("close", "client", null);
      }
      daemon.terminate();
    });
    // Both sides also emit "close", which is what the recording keeps.
    client.on("error", () => {});
    daemon.on("error", () => {});
  }
}
