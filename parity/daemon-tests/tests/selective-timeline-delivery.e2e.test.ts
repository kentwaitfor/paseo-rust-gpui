// After Paseo 0.22.4, packages/server/src/server/selective-timeline-delivery.e2e.test.ts. What changed:
// - Paseo puts entries in a timeline inside the daemon. Here the agents say them: Codex sends messages, in parts, and a
//   warning. The entries of plugins come from the provider in stand-ins/timeline-plugin.
// - Whether an agent is loaded shows in its status.
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, onTestFinished, test } from "vitest";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import type { SessionOutboundMessage } from "@getpaseo/protocol/messages";
import { DaemonClient, type WebSocketLike } from "@getpaseo/client/internal/daemon-client";
import { WebSocket } from "ws";
import { TestDaemon } from "../support/daemon-program.ts";

interface MessageWaiter {
  predicate(message: SessionOutboundMessage): boolean;
  resolve(message: SessionOutboundMessage): void;
  reject(error: Error): void;
  timeout: ReturnType<typeof setTimeout>;
}

class ConnectedClient {
  readonly messages: SessionOutboundMessage[] = [];
  private readonly waiters: MessageWaiter[] = [];
  private readonly unsubscribe: () => void;

  readonly client: DaemonClient;
  private readonly socket: WebSocket;

  constructor(client: DaemonClient, socket: WebSocket) {
    this.client = client;
    this.socket = socket;
    this.unsubscribe = client.subscribeRawMessages((message) => {
      this.messages.push(message);
      for (let waiterIndex = this.waiters.length - 1; waiterIndex >= 0; waiterIndex -= 1) {
        const waiter = this.waiters[waiterIndex];
        if (!waiter.predicate(message)) continue;
        clearTimeout(waiter.timeout);
        this.waiters.splice(waiterIndex, 1);
        waiter.resolve(message);
      }
    });
  }

  // These cases exercise the pre-owned-subscriptions selective timeline contract.
  async setLegacyTimelineMembership(agentIds: string[]): Promise<void> {
    const requestId = crypto.randomUUID();
    this.socket.send(
      JSON.stringify({
        type: "session",
        message: {
          type: "agent.timeline.set_subscription.request",
          requestId,
          agentIds,
        },
      }),
    );
    await this.next(
      (message) =>
        message.type === "agent.timeline.set_subscription.response" &&
        message.payload.requestId === requestId,
      "legacy timeline acknowledgement",
    );
  }

  async observeLegacyDirectory(subscriptionId: string): Promise<void> {
    const requestId = crypto.randomUUID();
    this.socket.send(
      JSON.stringify({
        type: "session",
        message: {
          type: "fetch_agents_request",
          requestId,
          subscribe: { subscriptionId },
        },
      }),
    );
    await this.next(
      (message) =>
        message.type === "fetch_agents_response" && message.payload.requestId === requestId,
      "legacy directory acknowledgement",
    );
  }

  clear(): void {
    this.messages.length = 0;
  }

  next(
    predicate: (message: SessionOutboundMessage) => boolean,
    description: string,
  ): Promise<SessionOutboundMessage> {
    const existing = this.messages.find(predicate);
    if (existing) return Promise.resolve(existing);
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        const index = this.waiters.findIndex((waiter) => waiter.resolve === resolve);
        if (index >= 0) this.waiters.splice(index, 1);
        reject(new Error(`Timed out waiting for ${description}`));
      }, 5_000);
      this.waiters.push({ predicate, resolve, reject, timeout });
    });
  }

  hasTimeline(agentId: string): boolean {
    return this.messages.some(
      (message) => message.type === "agent_stream" && message.payload.agentId === agentId,
    );
  }

  async barrier(label: string): Promise<void> {
    await this.client.ping({ requestId: `barrier-${label}` });
  }

  close(): void {
    this.unsubscribe();
    for (const waiter of this.waiters) {
      clearTimeout(waiter.timeout);
      waiter.reject(new Error("Client boundary closed"));
    }
    this.waiters.length = 0;
  }
}

function isAgentStream(agentId: string) {
  return (message: SessionOutboundMessage): boolean =>
    message.type === "agent_stream" && message.payload.agentId === agentId;
}

function isDedicatedAttention(agentId: string) {
  return (message: SessionOutboundMessage): boolean =>
    message.type === "agent_attention_required" && message.payload.agentId === agentId;
}

function isLegacyAttention(agentId: string) {
  return (message: SessionOutboundMessage): boolean =>
    message.type === "agent_stream" &&
    message.payload.agentId === agentId &&
    message.payload.event.type === "attention_required";
}

function dedicatedAttentionResult(message: SessionOutboundMessage, timelineLeaked: boolean) {
  if (message.type !== "agent_attention_required") {
    throw new Error(`Expected agent_attention_required, received ${message.type}`);
  }
  return {
    type: message.type,
    shouldNotify: message.payload.shouldNotify,
    timelineLeaked,
  };
}

function legacyAttentionResult(message: SessionOutboundMessage) {
  if (message.type !== "agent_stream" || message.payload.event.type !== "attention_required") {
    throw new Error(`Expected legacy attention_required agent_stream, received ${message.type}`);
  }
  return {
    type: message.type,
    eventType: message.payload.event.type,
    agentId: message.payload.agentId,
  };
}

let daemon: TestDaemon;
const clients: ConnectedClient[] = [];

beforeEach(async () => {
  daemon = await TestDaemon.start();
});

afterEach(async () => {
  for (const connected of clients) {
    connected.close();
    await connected.client.close().catch(() => undefined);
  }
  clients.length = 0;
  await daemon.close();
}, 30_000);

async function connect(input: {
  clientId: string;
  selective: boolean;
  timelineReplacementInvalidation?: boolean;
  timelineRewindOperations?: boolean;
  timelineNotifications?: boolean;
  pluginTimelineItems?: boolean;
  workspaceSetupBlocked?: boolean;
  ownedSubscriptions?: boolean;
}): Promise<ConnectedClient> {
  let socket!: WebSocket;
  const client = new DaemonClient({
    url: daemon.url,
    clientId: input.clientId,
    webSocketFactory: (url) => {
      socket = new WebSocket(url);
      return socket as unknown as WebSocketLike;
    },
    capabilities: {
      [CLIENT_CAPS.ownedSubscriptions]: input.ownedSubscriptions ?? false,
      [CLIENT_CAPS.selectiveAgentTimeline]: input.selective,
      [CLIENT_CAPS.pluginTimelineItems]: input.pluginTimelineItems ?? false,
      [CLIENT_CAPS.workspaceSetupBlocked]: input.workspaceSetupBlocked ?? false,
      ...(input.timelineNotifications === undefined
        ? {}
        : { [CLIENT_CAPS.timelineNotifications]: input.timelineNotifications }),
      [CLIENT_CAPS.timelineReplacementInvalidation]: input.timelineReplacementInvalidation ?? false,
      [CLIENT_CAPS.timelineRewindOperations]: input.timelineRewindOperations ?? false,
    },
    reconnect: { enabled: false },
  });
  await client.connect();
  const connected = new ConnectedClient(client, socket);
  clients.push(connected);
  return connected;
}

async function connectForFreshness(clientId: string): Promise<ConnectedClient> {
  return connect({ clientId, selective: true, ownedSubscriptions: true });
}

/** The agent answers with this text, and its turn ends. */
async function talk(connected: ConnectedClient, agentId: string, text: string): Promise<void> {
  await connected.client.sendMessage(agentId, `Respond with exactly: ${text}`);
  await connected.client.waitForFinish(agentId, 10_000);
}

/** The text of all messages. Codex sends a message in parts. */
function spoken(items: { type: string; text?: unknown }[]): string {
  return items.flatMap((item) => (item.type === "assistant_message" ? [item.text] : [])).join("");
}

async function createChatAtHead(connected: ConnectedClient, title: string) {
  const agent = await connected.client.createAgent({
    provider: "codex",
    cwd: daemon.workDir,
    title,
  });
  await talk(connected, agent.id, "Already on screen");
  const page = await connected.client.fetchAgentTimeline(agent.id, { direction: "tail" });
  if (!page.endCursor) throw new Error("Expected a timeline cursor");
  return { agentId: agent.id, head: { epoch: page.endCursor.epoch, seq: page.endCursor.seq } };
}

test("subscribing with a cursor answers whether each chat is at its head", async () => {
  const connected = await connectForFreshness("freshness-loaded");
  const atHead = await createChatAtHead(connected, "At head");
  const staleSeq = await createChatAtHead(connected, "Stale seq");
  const otherEpoch = await createChatAtHead(connected, "Other epoch");
  const noCursor = await createChatAtHead(connected, "No cursor");

  const observation = connected.client.observeTimeline(
    [atHead.agentId, staleSeq.agentId, otherEpoch.agentId, noCursor.agentId],
    {
      cursors: {
        [atHead.agentId]: atHead.head,
        [staleSeq.agentId]: { ...staleSeq.head, seq: staleSeq.head.seq - 1 },
        [otherEpoch.agentId]: { ...otherEpoch.head, epoch: "another-epoch" },
      },
    },
  );

  const answer = await observation.ready;
  expect(answer.timelines).toEqual({
    [atHead.agentId]: "current",
    [staleSeq.agentId]: "behind",
    [otherEpoch.agentId]: "behind",
  });
  // Only a current chat skips the fetch that would have delivered its agent row.
  expect(Object.keys(answer.agents ?? {})).toEqual([atHead.agentId]);
  expect(answer.agents?.[atHead.agentId]).toMatchObject({ id: atHead.agentId, title: "At head" });

  connected.clear();
  await talk(connected, atHead.agentId, "Arrives after the answer");
  await connected.next(isAgentStream(atHead.agentId), "live row after a current answer");
  await observation.release();
});

test("subscribing with a cursor answers behind for a stored agent and leaves it unloaded", async () => {
  const paseoHomeRoot = await mkdtemp(path.join(os.tmpdir(), "paseo-freshness-"));
  const folders = { paseoHomeRoot, workDir: path.join(paseoHomeRoot, "work") };
  await daemon.close();
  daemon = await TestDaemon.start(folders);
  const before = await connectForFreshness("freshness-before-restart");
  const stored = await createChatAtHead(before, "Stored");
  before.close();
  await before.client.close();
  await daemon.close();
  daemon = await TestDaemon.start(folders);
  onTestFinished(() => rm(paseoHomeRoot, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));

  const connected = await connectForFreshness("freshness-after-restart");
  const status = async () => (await connected.client.fetchAgent(stored.agentId))?.agent.status;
  expect(await status()).toBe("closed");
  const observation = connected.client.observeTimeline([stored.agentId], {
    cursors: { [stored.agentId]: stored.head },
  });

  const answer = await observation.ready;
  expect(answer.timelines).toEqual({ [stored.agentId]: "behind" });
  expect(answer.agents).toEqual({});
  expect(await status()).toBe("closed");
  await observation.release();
});

test("notification timeline items are sent only to clients that advertise support", async () => {
  const capable = await connect({
    clientId: "notification-capable",
    selective: false,
    timelineNotifications: true,
  });
  const legacy = await connect({
    clientId: "notification-legacy",
    selective: false,
    timelineNotifications: false,
  });
  const agent = await capable.client.createAgent({
    provider: "codex",
    cwd: daemon.workDir,
    title: "Notification compatibility",
  });
  capable.clear();
  legacy.clear();

  await capable.client.sendMessage(
    agent.id,
    "WARN Capable clients only\nRespond with exactly: Visible to every client",
  );
  await capable.client.waitForFinish(agent.id, 10_000);
  await Promise.all([
    capable.next(isAgentStream(agent.id), "capable timeline delivery"),
    legacy.next(isAgentStream(agent.id), "legacy timeline delivery"),
  ]);
  await Promise.all([
    capable.barrier("notification-capable"),
    legacy.barrier("notification-legacy"),
  ]);

  const capableLiveItems = capable.messages.flatMap((message) =>
    message.type === "agent_stream" && message.payload.event.type === "timeline"
      ? [message.payload.event.item]
      : [],
  );
  const legacyLiveItems = legacy.messages.flatMap((message) =>
    message.type === "agent_stream" && message.payload.event.type === "timeline"
      ? [message.payload.event.item]
      : [],
  );
  expect(capableLiveItems.some((item) => item.type === "notification")).toBe(true);
  expect(legacyLiveItems.some((item) => item.type === "notification")).toBe(false);
  expect(spoken(legacyLiveItems)).toBe("Visible to every client");

  const [capableTimeline, legacyTimeline] = await Promise.all([
    capable.client.fetchAgentTimeline(agent.id, { direction: "tail", projection: "canonical" }),
    legacy.client.fetchAgentTimeline(agent.id, { direction: "tail", projection: "canonical" }),
  ]);
  expect(capableTimeline.entries.some((entry) => entry.item.type === "notification")).toBe(true);
  expect(legacyTimeline.entries.some((entry) => entry.item.type === "notification")).toBe(false);
  expect(spoken(legacyTimeline.entries.map((entry) => entry.item))).toBe("Visible to every client");
  expect(legacyTimeline.window).toEqual(capableTimeline.window);
  expect(legacyTimeline.endCursor).toEqual(capableTimeline.endCursor);
});

test("plugin timeline items are sent only to clients that advertise support (phase 7)", async () => {
  await daemon.close();
  daemon = await TestDaemon.start({ timelinePlugin: true });
  const capable = await connect({
    clientId: "plugin-shared",
    selective: false,
    pluginTimelineItems: true,
  });
  const legacy = await connect({
    clientId: "plugin-shared",
    selective: false,
    pluginTimelineItems: false,
  });
  const agent = await capable.client.createAgent({
    provider: "timeline-items",
    cwd: daemon.workDir,
    title: "Plugin compatibility",
  });
  capable.clear();
  legacy.clear();

  const row = (text: string) => ({
    item: {
      type: "plugin",
      id: "compat-row",
      pluginId: "timeline-items",
      kind: "notice",
      version: 1,
      data: { text },
    },
  });
  const message = { type: "assistant_message", id: "message", text: "Visible to every client" };
  const shown = [row("Capable clients only"), row("Updated"), { item: message }];
  await capable.client.sendMessage(agent.id, `SHOW ${JSON.stringify(shown)}`);
  await capable.client.waitForFinish(agent.id, 10_000);
  await Promise.all([
    capable.next(isAgentStream(agent.id), "capable timeline delivery"),
    legacy.next(isAgentStream(agent.id), "legacy timeline delivery"),
  ]);
  await Promise.all([capable.barrier("plugin-capable"), legacy.barrier("plugin-legacy")]);

  const capableLiveItems = capable.messages.flatMap((message) =>
    message.type === "agent_stream" && message.payload.event.type === "timeline"
      ? [message.payload.event.item]
      : [],
  );
  const legacyLiveItems = legacy.messages.flatMap((message) =>
    message.type === "agent_stream" && message.payload.event.type === "timeline"
      ? [message.payload.event.item]
      : [],
  );
  expect(capableLiveItems.some((item) => item.type === "plugin")).toBe(true);
  expect(legacyLiveItems.some((item) => item.type === "plugin")).toBe(false);
  expect(legacyLiveItems).toContainEqual(
    expect.objectContaining({ type: "assistant_message", text: "Visible to every client" }),
  );

  for (const projection of ["canonical", "projected"] as const) {
    const [capableTimeline, legacyTimeline] = await Promise.all([
      capable.client.fetchAgentTimeline(agent.id, { direction: "tail", projection }),
      legacy.client.fetchAgentTimeline(agent.id, { direction: "tail", projection }),
    ]);
    expect(capableTimeline.entries.some((entry) => entry.item.type === "plugin")).toBe(true);
    expect(legacyTimeline.entries.some((entry) => entry.item.type === "plugin")).toBe(false);
    expect(legacyTimeline.entries).toContainEqual(
      expect.objectContaining({
        item: expect.objectContaining({
          type: "assistant_message",
          text: "Visible to every client",
        }),
      }),
    );
    expect(legacyTimeline.window).toEqual(capableTimeline.window);
    expect(legacyTimeline.endCursor).toEqual(capableTimeline.endCursor);
    expect(legacyTimeline.entries.flatMap((entry) => entry.collapsed)).not.toContain("identity");
  }
});

test("a rewind reaches each client in the shape it can apply (phase 2)", async () => {
  const initiating = await connect({
    clientId: "rewind-initiating",
    selective: true,
    timelineReplacementInvalidation: true,
    timelineRewindOperations: true,
  });
  const capable = await connect({
    clientId: "rewind-capable",
    selective: true,
    timelineReplacementInvalidation: true,
    timelineRewindOperations: true,
  });
  const passive = await connect({
    clientId: "rewind-passive",
    selective: true,
    timelineReplacementInvalidation: true,
  });
  const unrelated = await connect({
    clientId: "rewind-unrelated",
    selective: true,
    timelineReplacementInvalidation: true,
  });
  const legacy = await connect({ clientId: "rewind-legacy", selective: false });
  const agent = await initiating.client.createAgent({
    provider: "mock",
    cwd: "/tmp",
    title: "Rewind routing",
    model: "ten-second-stream",
  });

  await Promise.all([
    initiating.setLegacyTimelineMembership([agent.id]),
    capable.setLegacyTimelineMembership([agent.id]),
    passive.setLegacyTimelineMembership([agent.id]),
    unrelated.setLegacyTimelineMembership([]),
  ]);
  await initiating.client.sendMessage(agent.id, "Keep this prompt");
  await initiating.client.cancelAgent(agent.id);
  await initiating.client.sendMessage(agent.id, "Rewind this prompt");
  await initiating.client.cancelAgent(agent.id);
  const loaded = await initiating.client.fetchAgentTimeline(agent.id, {
    direction: "tail",
    limit: 0,
  });
  const target = loaded.entries.find(
    (entry) => entry.item.type === "user_message" && entry.item.text === "Rewind this prompt",
  );
  if (!target || target.item.type !== "user_message" || !target.item.messageId) {
    throw new Error("Expected rewindable user message");
  }
  const epoch = loaded.epoch;
  const legacyEpoch = `${epoch}.r1`;

  for (const connected of [initiating, capable, passive, unrelated, legacy]) connected.clear();
  await initiating.client.rewindAgent(agent.id, target.item.messageId, "conversation");
  await Promise.all(
    [initiating, capable, passive, unrelated, legacy].map((connected, index) =>
      connected.barrier(`rewind-${index}`),
    ),
  );

  const rewind = {
    type: "agent.timeline.rewind",
    payload: {
      agentId: agent.id,
      epoch,
      seq: loaded.window.nextSeq,
      retireFromSeq: target.seqStart,
    },
  };
  const timelineChanges = (connected: ConnectedClient) =>
    connected.messages.filter(
      (message) =>
        message.type === "agent.timeline.rewind" || message.type === "agent.timeline.replacement",
    );
  expect(
    initiating.messages.filter((message) => message.type === "agent.rewind.response"),
  ).toHaveLength(1);
  // A client that applies rewinds keeps its history and epoch, including the one that asked.
  expect(timelineChanges(initiating)).toEqual([
    expect.objectContaining({ ...rewind, payload: expect.objectContaining(rewind.payload) }),
  ]);
  expect(timelineChanges(capable)).toEqual([
    expect.objectContaining({ ...rewind, payload: expect.objectContaining(rewind.payload) }),
  ]);
  // An older client only drops history on an epoch change, so it sees a new one.
  expect(timelineChanges(passive)).toEqual([
    expect.objectContaining({
      type: "agent.timeline.replacement",
      payload: expect.objectContaining({ agentId: agent.id, epoch: legacyEpoch }),
    }),
  ]);
  expect(passive.hasTimeline(agent.id)).toBe(false);
  expect(timelineChanges(unrelated)).toEqual([]);
  expect(unrelated.hasTimeline(agent.id)).toBe(false);
  // A client older than replacement messages gets the remaining rows under the new epoch.
  const legacyRows = legacy.messages.filter(isAgentStream(agent.id));
  expect(
    legacyRows.map((message) => message.type === "agent_stream" && message.payload.epoch),
  ).toEqual(legacyRows.map(() => legacyEpoch));
  expect(
    legacyRows.flatMap((message) =>
      message.type === "agent_stream" &&
      message.payload.event.type === "timeline" &&
      message.payload.event.item.type === "user_message"
        ? [message.payload.event.item.text]
        : [],
    ),
  ).toEqual(["Keep this prompt"]);

  // A capable reader catches up from where it was; an older one is reset to the new epoch.
  const capableCatchUp = await capable.client.fetchAgentTimeline(agent.id, {
    direction: "after",
    cursor: { epoch, seq: loaded.endCursor!.seq },
    limit: 50,
  });
  expect(capableCatchUp).toMatchObject({
    epoch,
    reset: false,
    retirements: [{ seq: loaded.window.nextSeq, retireFromSeq: target.seqStart }],
    entries: [],
  });
  const olderCatchUp = await passive.client.fetchAgentTimeline(agent.id, {
    direction: "after",
    cursor: { epoch, seq: loaded.endCursor!.seq },
    limit: 50,
  });
  expect(olderCatchUp).toMatchObject({ epoch: legacyEpoch, reset: true, staleCursor: true });
  expect(olderCatchUp.retirements).toBeUndefined();
  expect(olderCatchUp.endCursor?.epoch).toBe(legacyEpoch);
  const texts = (page: typeof olderCatchUp) =>
    page.entries.flatMap((entry) => (entry.item.type === "user_message" ? [entry.item.text] : []));
  expect(texts(olderCatchUp)).toEqual(["Keep this prompt"]);
  // Its cursor under the new epoch keeps working.
  const olderNext = await passive.client.fetchAgentTimeline(agent.id, {
    direction: "after",
    cursor: olderCatchUp.endCursor!,
    limit: 50,
  });
  expect(olderNext).toMatchObject({ epoch: legacyEpoch, reset: false, entries: [] });

  // Live rows after the rewind carry each client's epoch.
  for (const connected of [capable, passive]) connected.clear();
  await initiating.client.sendMessage(agent.id, "After the rewind");
  await initiating.client.cancelAgent(agent.id);
  await Promise.all([capable.barrier("after-capable"), passive.barrier("after-passive")]);
  const liveEpochs = (connected: ConnectedClient) => [
    ...new Set(
      connected.messages.flatMap((message) =>
        message.type === "agent_stream" &&
        message.payload.agentId === agent.id &&
        message.payload.event.type === "timeline"
          ? [message.payload.epoch]
          : [],
      ),
    ),
  ];
  expect(liveEpochs(capable)).toEqual([epoch]);
  expect(liveEpochs(passive)).toEqual([legacyEpoch]);
}, 30_000);

test("subscription acknowledgements stay on the requesting socket of a retained session", async () => {
  const legacy = await connect({ clientId: "shared-client", selective: false });
  const capable = await connect({ clientId: "shared-client", selective: true });
  legacy.clear();
  capable.clear();

  await capable.setLegacyTimelineMembership(["agent-a"]);
  await capable.barrier("targeted-subscription-ack");

  expect(
    legacy.messages.some((message) => message.type === "agent.timeline.set_subscription.response"),
  ).toBe(false);
});

test("real WebSocket sessions enforce selective delivery, retained resets, downgrade, and dedicated attention", async () => {
  const legacy = await connect({ clientId: "legacy-client", selective: false });
  let capable = await connect({ clientId: "capable-client", selective: true });
  const workspaceId = await createAttentionWorkspace(legacy.client);
  const agents = await Promise.all(
    ["A", "B", "C"].map((title) =>
      legacy.client.createAgent({
        provider: "codex",
        cwd: daemon.paseoHome,
        title: `Selective ${title}`,
        workspaceId,
        modeId: "full-access",
      }),
    ),
  );
  const [agentA, agentB, agentC] = agents;
  const settled = async (label: string) => {
    await Promise.all([legacy.barrier(label), capable.barrier(label)]);
    legacy.clear();
    capable.clear();
  };
  await settled("created");

  await talk(legacy, agentC.id, "before membership");
  await legacy.next(isAgentStream(agentC.id), "legacy global delivery before membership");
  await capable.barrier("before-membership");
  expect(capable.hasTimeline(agentC.id)).toBe(false);

  await capable.setLegacyTimelineMembership([agentA.id, agentB.id]);
  await settled("two members");
  await talk(legacy, agentA.id, "viewed A");
  await talk(legacy, agentB.id, "viewed B");
  await talk(legacy, agentC.id, "unviewed C");
  await Promise.all([
    capable.next(isAgentStream(agentA.id), "capable A delivery"),
    capable.next(isAgentStream(agentB.id), "capable B delivery"),
    legacy.next(isAgentStream(agentC.id), "legacy C delivery"),
  ]);
  await capable.barrier("unviewed-c");
  expect(capable.hasTimeline(agentC.id)).toBe(false);

  await capable.setLegacyTimelineMembership([agentB.id]);
  await settled("one member");
  await talk(legacy, agentA.id, "removed A");
  await talk(legacy, agentB.id, "retained B");
  await Promise.all([
    legacy.next(isAgentStream(agentA.id), "legacy removed A delivery"),
    capable.next(isAgentStream(agentB.id), "capable retained B delivery"),
  ]);
  await capable.barrier("removed-a");
  expect(capable.hasTimeline(agentA.id)).toBe(false);

  capable.close();
  await capable.client.close();
  clients.splice(clients.indexOf(capable), 1);
  capable = await connect({ clientId: "capable-client", selective: true });
  await settled("resumed");
  await talk(legacy, agentB.id, "after capable resume");
  await legacy.next(isAgentStream(agentB.id), "legacy delivery after capable resume");
  await capable.barrier("resumed-membership-reset");
  expect(capable.hasTimeline(agentB.id)).toBe(false);

  await Promise.all([
    legacy.observeLegacyDirectory("legacy-directory"),
    capable.observeLegacyDirectory("capable-directory"),
  ]);
  capable.client.sendHeartbeat({
    deviceType: "mobile",
    focusedAgentId: null,
    lastActivityAt: new Date().toISOString(),
    appVisible: true,
  });
  await settled("directories");
  const attention = capable.next(
    isDedicatedAttention(agentC.id),
    "capable dedicated attention notification",
  );
  const legacyAttention = legacy.next(
    isLegacyAttention(agentC.id),
    "legacy attention stream notification",
  );
  await legacy.client.sendMessage(agentC.id, "finish attention boundary test");
  const [attentionMessage, legacyAttentionMessage] = await Promise.all([
    attention,
    legacyAttention,
  ]);
  await capable.barrier("attention-delivery");
  expect({
    capable: dedicatedAttentionResult(attentionMessage, capable.hasTimeline(agentC.id)),
    legacy: legacyAttentionResult(legacyAttentionMessage),
  }).toEqual({
    capable: {
      type: "agent_attention_required",
      shouldNotify: true,
      timelineLeaked: false,
    },
    legacy: {
      type: "agent_stream",
      eventType: "attention_required",
      agentId: agentC.id,
    },
  });

  capable.close();
  await capable.client.close();
  clients.splice(clients.indexOf(capable), 1);
  const downgraded = await connect({ clientId: "capable-client", selective: false });
  downgraded.clear();
  await talk(legacy, agentA.id, "after downgrade");
  const downgradedDelivery = await downgraded.next(
    isAgentStream(agentA.id),
    "legacy global delivery after capability downgrade",
  );

  expect(downgradedDelivery.type).toBe("agent_stream");
}, 30_000);

test("blocked setup remains readable on mixed-capability sockets sharing a session (phase 3)", async () => {
  await daemon.close();
  const root = await mkdtemp(path.join(os.tmpdir(), "paseo-blocked-compat-"));
  onTestFinished(() => rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
  const projects = path.join(root, ".paseo", "projects");
  await mkdir(projects, { recursive: true });
  const workspace = {
    workspaceId: "blocked-workspace",
    projectId: "project",
    cwd: root,
    kind: "directory",
    displayName: "Fork PR",
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    untrustedSource: {
      kind: "change_request",
      forge: "github",
      number: 42,
      headRepository: "contributor/project",
    },
    background: false,
    title: null,
    branch: null,
    worktreeRoot: null,
    baseBranch: null,
    isPaseoOwnedWorktree: false,
    isPaseoOwnedDirectory: false,
    mainRepoRoot: null,
    archivedAt: null,
    autoArchivedChangeRequestUrl: null,
    pinnedAt: null,
  };
  await writeFile(path.join(projects, "workspaces.json"), JSON.stringify([workspace]));
  daemon = await TestDaemon.start({ paseoHomeRoot: root });
  const legacy = await connect({ clientId: "setup-shared", selective: false });
  const capable = await connect({
    clientId: "setup-shared",
    selective: false,
    workspaceSetupBlocked: true,
  });
  const oldStatus = await legacy.client.fetchWorkspaceSetupStatus(workspace.workspaceId);
  const newStatus = await capable.client.fetchWorkspaceSetupStatus(workspace.workspaceId);
  expect(oldStatus.snapshot).toMatchObject({
    status: "failed",
    error:
      "Workspace setup is blocked pending approval of code from a fork pull request. Update Paseo to review and run setup.",
  });
  expect(newStatus.snapshot).toMatchObject({
    status: "blocked",
    error: null,
    blockedSource: workspace.untrustedSource,
  });
  expect(oldStatus.snapshot?.detail).toEqual(newStatus.snapshot?.detail);
});

test("plugin items are gated in provider child streams, child fetches, and rewind replay (phase 7)", async () => {
  await daemon.close();
  daemon = await TestDaemon.start({ timelinePlugin: true });
  const legacy = await connect({ clientId: "provider-shared", selective: false });
  const capable = await connect({
    clientId: "provider-shared",
    selective: false,
    pluginTimelineItems: true,
  });
  const agent = await capable.client.createAgent({
    provider: "timeline-items",
    cwd: daemon.workDir,
  });
  const plugin = {
    type: "plugin" as const,
    id: "provider-row",
    pluginId: "timeline-items",
    kind: "notice",
    version: 1,
    data: { text: "Provider notice" },
  };
  const childMessage = { type: "assistant_message", text: "Child result" };
  const shown = [
    { item: plugin },
    { child: "child", item: plugin },
    { child: "child", item: { ...childMessage, id: "child-message" } },
  ];
  await capable.client.sendMessage(agent.id, `SHOW ${JSON.stringify(shown)}`);
  function childResult(message: SessionOutboundMessage): boolean {
    return (
      message.type === "agent.provider_subagents.update" &&
      message.payload.kind === "timeline" &&
      message.payload.item.type === "assistant_message"
    );
  }
  await Promise.all([
    capable.next(childResult, "capable child result"),
    legacy.next(childResult, "legacy child result"),
  ]);
  function childItems(client: ConnectedClient) {
    return client.messages.flatMap((message) =>
      message.type === "agent.provider_subagents.update" && message.payload.kind === "timeline"
        ? [message.payload.item]
        : [],
    );
  }
  expect(childItems(capable)).toContainEqual(plugin);
  expect(childItems(legacy)).toEqual([expect.objectContaining(childMessage)]);
  const childId = capable.messages.flatMap((message) =>
    message.type === "agent.provider_subagents.update" && message.payload.kind === "timeline"
      ? [message.payload.subagentId]
      : [],
  )[0];
  const oldChild = await legacy.client.fetchProviderSubagentTimeline(agent.id, childId);
  const newChild = await capable.client.fetchProviderSubagentTimeline(agent.id, childId);
  expect(newChild.rows.map((row) => row.item)).toContainEqual(plugin);
  expect(oldChild.rows.map((row) => row.item)).toEqual([
    expect.objectContaining(childMessage),
  ]);
  expect(oldChild.window).toEqual(newChild.window);

  await capable.client.sendMessage(agent.id, "Kept prompt");
  await capable.client.cancelAgent(agent.id);
  await capable.client.sendMessage(agent.id, "Rewind target");
  await capable.client.cancelAgent(agent.id);
  const timeline = await capable.client.fetchAgentTimeline(agent.id, {
    direction: "tail",
    projection: "canonical",
  });
  const targetMessageId = rewindMessageId(timeline, "Rewind target");
  capable.clear();
  legacy.clear();
  await capable.client.rewindAgent(agent.id, targetMessageId, "conversation");
  await Promise.all([capable.barrier("provider-rewind"), legacy.barrier("provider-rewind")]);
  function replayItems(client: ConnectedClient) {
    return client.messages.flatMap((message) =>
      message.type === "agent_stream" && message.payload.event.type === "timeline"
        ? [message.payload.event.item]
        : [],
    );
  }
  expect(replayItems(capable)).toContainEqual(plugin);
  expect(replayItems(legacy).some((item) => item.type === "plugin")).toBe(false);
  expect(replayItems(legacy)).toContainEqual(
    expect.objectContaining({ type: "user_message", text: "Kept prompt" }),
  );
  expect(replayItems(legacy)).not.toContainEqual(
    expect.objectContaining({ type: "user_message", text: "Rewind target" }),
  );
});

async function createAttentionWorkspace(client: DaemonClient): Promise<string> {
  const result = await client.createWorkspace({
    source: { kind: "directory", path: daemon.paseoHome },
  });
  if (!result.workspace) throw new Error(result.error ?? "Expected workspace");
  return result.workspace.id;
}

function rewindMessageId(
  timeline: Awaited<ReturnType<DaemonClient["fetchAgentTimeline"]>>,
  text: string,
): string {
  const target = timeline.entries.find(
    (entry) => entry.item.type === "user_message" && entry.item.text === text,
  );
  if (target?.item.type !== "user_message" || !target.item.messageId)
    throw new Error("Expected rewind target");
  return target.item.messageId;
}
