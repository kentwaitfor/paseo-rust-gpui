import { createServer, type ServerResponse } from "node:http";
import { once } from "node:events";
import type { AddressInfo } from "node:net";

export interface ModelEvent {
  type: string;
  [key: string]: unknown;
}

/** Writes events as the model's stream. */
export function send(response: ServerResponse, events: ModelEvent[]): void {
  for (const event of events) response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
}

/** The daemon also asks the model for titles of agents and names of branches. */
const OWN_QUESTION = /Generate (a|an) (title|concise|short|git)/i;

/** A model whose test decides each answer. `path` is where the program asks it. */
export class OwnModel {
  /** What the agents asked, without the questions of the daemon itself. */
  readonly requests: string[] = [];
  readonly url: string;
  readonly #server: ReturnType<typeof createServer>;

  private constructor(server: ReturnType<typeof createServer>) {
    this.#server = server;
    this.url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  }

  static async start(
    path: string,
    answer: (response: ServerResponse, index: number) => void | Promise<void>,
  ): Promise<OwnModel> {
    let model: OwnModel;
    const server = createServer({ maxHeaderSize: 1024 * 1024 }, async (request, response) => {
      let body = "";
      for await (const chunk of request) body += chunk;
      const pathname = new URL(request.url ?? "/", "http://localhost").pathname;
      if (request.method !== "POST" || pathname !== path || OWN_QUESTION.test(body)) {
        const found = pathname === `${path}/count_tokens`;
        response.writeHead(found ? 200 : 404, { "content-type": "application/json" });
        response.end(found ? JSON.stringify({ input_tokens: 20_236 }) : "{}");
        return;
      }
      const index = model.requests.push(body) - 1;
      response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
      await answer(response, index);
      response.end();
    });
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    model = new OwnModel(server);
    return model;
  }

  async stop(): Promise<void> {
    this.#server.closeAllConnections();
    this.#server.close();
    await once(this.#server, "close");
  }
}
