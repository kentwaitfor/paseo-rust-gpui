import { expect } from "vitest";
import type { TestDaemon } from "./daemon-program.ts";
import { ownerRequest, readOwnerEndpointFromHome } from "./owner-request.ts";

export const PATH = "/_internal/mcp/agents";
export const SECRET = /Bearer [\w-]{43}/;
export const INITIALIZE = {
  protocolVersion: "2025-03-26",
  capabilities: {},
  clientInfo: { name: "agent-tools-test", version: "1.0.0" },
};

export type Fields = Record<string, unknown>;
export interface ToolResult {
  content: { type: string; text: string }[];
  structuredContent?: Fields;
  isError?: boolean;
}

/** One caller of the daemon's tools. */
export class Tools {
  readonly #url: string;
  readonly #init: RequestInit;

  constructor(url: string, auth: string | RequestInit = {}) {
    this.#url = url;
    this.#init = typeof auth === "string" ? { headers: { authorization: `Bearer ${auth}` } } : auth;
  }

  ask(method = "initialize", params: Fields = INITIALIZE, init: RequestInit = {}): Promise<Response> {
    return fetch(this.#url, {
      method: "POST",
      body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
      ...this.#init,
      ...init,
      headers: {
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
        ...(this.#init.headers as Record<string, string>),
        ...(init.headers as Record<string, string>),
      },
    });
  }

  async status(): Promise<number> {
    const response = await this.ask();
    await response.text();
    return response.status;
  }

  async list(): Promise<{ name: string; [key: string]: unknown }[]> {
    return (await this.#result("tools/list", {})).tools as { name: string }[];
  }

  async names(): Promise<string[]> {
    return (await this.list()).map(({ name }) => name);
  }

  async call(name: string, args: Fields = {}): Promise<ToolResult> {
    return (await this.#result("tools/call", { name, arguments: args })) as unknown as ToolResult;
  }

  async use(name: string, args: Fields = {}): Promise<Fields> {
    const result = await this.call(name, args);
    expect(result.isError, JSON.stringify(result.content)).toBeFalsy();
    return result.structuredContent!;
  }

  async #result(method: string, params: Fields): Promise<Fields> {
    const response = await this.ask(method, params);
    expect(response.status).toBe(200);
    const text = await response.text();
    const data = text.split("\n").find((line) => line.startsWith("data: "));
    const answer = JSON.parse(data?.slice("data: ".length) ?? text) as { result?: Fields; error?: unknown };
    expect(answer.error).toBeUndefined();
    return answer.result!;
  }
}

export const url = (daemon: TestDaemon) => `http://127.0.0.1:${daemon.port}${PATH}`;

/** The user's own way in. With an agent's id, the tools are those of that agent. */
export async function owner(daemon: TestDaemon, caller?: string): Promise<Tools> {
  const from = caller ? `?callerAgentId=${caller}` : "";
  return new Tools(url(daemon) + from, ownerRequest(await readOwnerEndpointFromHome(daemon.paseoHome)));
}
