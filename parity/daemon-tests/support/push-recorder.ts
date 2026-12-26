import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import http from "node:http";
import type { AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const SETTLE_MS = 300;

export interface Push {
  tokens: string[];
  payload: { title: string; body: string; data: Record<string, unknown> };
}

/**
 * Records what a daemon sends to the push service, and sends nothing on. In a daemon that runs in Node, a file that is
 * loaded first takes the messages. Another daemon sends them to the server here.
 */
export class PushRecorder {
  readonly #folder = mkdtempSync(path.join(os.tmpdir(), "paseo-pushes-"));
  readonly #server = http.createServer(async (request, response) => {
    let text = "";
    for await (const part of request.setEncoding("utf8")) text += part;
    const messages = JSON.parse(text) as unknown[];
    appendFileSync(this.#log, `${JSON.stringify(messages)}\n`);
    response.setHeader("content-type", "application/json");
    response.end(JSON.stringify({ data: messages.map((_, index) => ({ status: "ok", id: `ticket-${index}` })) }));
  });

  static async start(): Promise<PushRecorder> {
    const recorder = new PushRecorder();
    await new Promise<void>((resolve) => recorder.#server.listen(0, "127.0.0.1", resolve));
    return recorder;
  }

  /** The variables that the daemon needs. */
  get env(): Record<string, string> {
    const standIn = path.join(import.meta.dirname, "..", "stand-ins", "push-service.mjs");
    const { port } = this.#server.address() as AddressInfo;
    return {
      NODE_OPTIONS: `--import=${pathToFileURL(standIn)}`,
      PARITY_PUSH_LOG: this.#log,
      PASEO_PUSH_URL: `http://127.0.0.1:${port}/`,
    };
  }

  /** Every push so far. It waits a moment, because the daemon is another process. */
  async sent(): Promise<Push[]> {
    await delay(SETTLE_MS);
    if (!existsSync(this.#log)) return [];
    const lines = readFileSync(this.#log, "utf8").trim().split("\n");
    return lines.map((line) => {
      const messages = JSON.parse(line) as ({ to: string } & Push["payload"])[];
      const [{ title, body, data }] = messages;
      return { tokens: messages.map(({ to }) => to), payload: { title, body, data } };
    });
  }

  remove(): void {
    this.#server.close();
    this.#server.closeAllConnections();
    rmSync(this.#folder, { recursive: true, force: true });
  }

  get #log(): string {
    return path.join(this.#folder, "pushes.jsonl");
  }
}
