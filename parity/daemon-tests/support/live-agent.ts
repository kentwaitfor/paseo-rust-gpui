import type { AgentTimelineItem } from "@getpaseo/protocol/agent-types";
import { expect } from "vitest";
import type { DaemonClient } from "./daemon-client.ts";

type NewAgent = Parameters<DaemonClient["createAgent"]>[0];

/** An agent of a client, with what Paseo's own tests of a provider do with a session. */
export class LiveAgent {
  /** What it asked the user for so far. */
  readonly asked: { id: string; name: string; kind: string }[] = [];
  readonly client: DaemonClient;
  readonly id: string;

  private constructor(client: DaemonClient, id: string) {
    this.client = client;
    this.id = id;
    client.subscribeRawMessages((message) => {
      if (message.type !== "agent_permission_request" || message.payload.agentId !== id) return;
      this.asked.push(message.payload.request);
    });
  }

  static async create(client: DaemonClient, options: NewAgent): Promise<LiveAgent> {
    await client.observeEvents(["agent_permission_request"]).ready;
    return new LiveAgent(client, (await client.createAgent(options)).id);
  }

  static of(client: DaemonClient, id: string): LiveAgent {
    return new LiveAgent(client, id);
  }

  async run(text: string, options?: Parameters<DaemonClient["sendAgentMessage"]>[2]) {
    const before = (await this.timeline()).length;
    await this.client.sendAgentMessage(this.id, text, options);
    return this.finish(before);
  }

  /** What the turn said that goes on now. `before` is how much was there earlier. */
  async finish(before: number): Promise<{ finalText: string; timeline: AgentTimelineItem[] }> {
    const end = await this.client.waitForFinish(this.id, 60_000);
    expect(end).toMatchObject({ status: "idle", error: null });
    const timeline = (await this.timeline()).slice(before);
    const said = timeline.flatMap((item) => (item.type === "assistant_message" ? [item.text] : []));
    return { finalText: said.at(-1) ?? "", timeline };
  }

  async timeline(): Promise<AgentTimelineItem[]> {
    const options = { direction: "tail", limit: 0, projection: "canonical" } as const;
    return (await this.client.fetchAgentTimeline(this.id, options)).entries.map(({ item }) => item);
  }

  async state() {
    return (await this.client.fetchAgent(this.id))!.agent;
  }

  async pending() {
    return (await this.state()).pendingPermissions;
  }

  /** Answers what it asks for, and waits until its turn is over. */
  async answer(response: Parameters<DaemonClient["respondToPermission"]>[2]): Promise<void> {
    await this.client.respondToPermission(this.id, (await this.pending())[0]!.id, response);
    const isDone = async () => {
      const { status, pendingPermissions } = await this.state();
      // The daemon can list the answered request once more.
      return status === "idle" && pendingPermissions.length === 0;
    };
    await expect.poll(isDone, { timeout: 30_000 }).toBe(true);
  }

  /** What the helpers of the provider said. */
  async helpersSaid(): Promise<string> {
    const { subagents } = await this.client.listProviderSubagents(this.id);
    const texts = subagents.map(async ({ id }) => {
      const { rows } = await this.client.fetchProviderSubagentTimeline(this.id, id, { direction: "tail", limit: 0 });
      return rows.map(({ item }) => (item.type === "assistant_message" ? item.text : "")).join("");
    });
    return (await Promise.all(texts)).join("\n");
  }
}
