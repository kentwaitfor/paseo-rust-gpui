// Chats of a make-believe daemon, for the recordings. Their history is the one of the published
// daemon.

const { AgentTimeline } = await import(
  new URL("../../parity/node_modules/@getpaseo/server/dist/server/server/agent/timeline/index.js", import.meta.url)
);

/** As it is after its way over the network. */
export const sent = (value) => JSON.parse(JSON.stringify(value));
/** One agent at work, and what its daemon keeps of it. */
export class World {
  timeline = new AgentTimeline();
  minute = 0;
  turn = null;
  turns = 0;
  prompts = 0;
  replies = 0;
  calls = 0;
  epochs = 0;

  constructor(random, agentId = "agent") {
    this.scope = { agentId };
    this.random = random;
    this.pick = (list) => list[Math.floor(random() * list.length)];
    this.maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
    this.hasTurnIds = random() < 0.8;
    this.hasMessageIds = random() < 0.8;
    this.knowsClientIds = random() < 0.85;
    this.provider = this.pick(["claude", "codex"]);
  }

  now() {
    this.minute += this.random() < 0.7 ? 1 : 0;
    return new Date(Date.UTC(2026, 0, 1, 0, 0, this.minute, 250)).toISOString();
  }

  async start() {
    await this.timeline.create(this.scope, { epoch: `epoch-${++this.epochs}` });
  }

  text() {
    return this.pick(["a", "ab", "abc", "b", " ", "\n", "\r\n", "\u00a0", "ä😀", "a b\n", "abcabc", "Done."]);
  }

  startTurn() {
    this.turn = { id: this.hasTurnIds ? `turn ${++this.turns}` : undefined };
  }

  detail() {
    const task = () => ({
      content: this.pick(["one", " two ", " "]), status: this.pick(["pending", "in_progress", "completed", "odd"]),
      activeForm: this.maybe(this.pick(["doing", " "]), 0.3),
    });
    return this.pick([
      () => ({
        type: "shell", command: this.pick(["ls", "cat"]), output: this.maybe(this.pick(["", "out"])),
        exitCode: this.maybe(this.pick([0, 1, null])),
      }),
      () => ({ type: "read", filePath: "/a", content: this.maybe("text"), offset: this.maybe(1.5) }),
      () => ({ type: "unknown", input: this.pick([null, {}, "in", { a: 1 }, [1]]), output: this.pick([null, {}, { b: 1 }]) }),
      () => ({ type: "unknown", input: { todos: [task(), task()].slice(this.pick([0, 1])) }, output: null }),
      () => ({ type: "unknown", input: { plan: [{ step: " s ", status: "completed" }, { step: this.pick(["", "t"]) }] }, output: null }),
    ])();
  }

  call(callId) {
    const status = this.pick(["running", "running", "completed", "completed", "failed", "canceled"]);
    return {
      type: "tool_call", callId, status, detail: this.detail(),
      name: this.pick(["Bash", "Bash", "TodoWrite", "update_plan", "TaskCreate", "agent_message", " to-do.write", "update-plan", "Todo Write"]),
      error: status === "failed" ? this.pick(["bad", { message: "bad" }]) : null,
      metadata: this.maybe(this.pick([{}, { a: 1 }, { b: { c: 1 } }]), 0.4),
      mcp: this.maybe({ server: "s", tool: this.pick(["t", "u"]) }, 0.2),
      agentMessage: this.maybe({ event: "message", sender: { id: "x" }, text: "hi" }, 0.1),
    };
  }

  todos() {
    const count = this.pick([0, 1, 2, 2, 3]);
    return Array.from({ length: count }, (_, index) => ({
      text: `task ${index}`, completed: this.random() < 0.2, id: this.maybe(`${index}`, 0.3),
      status: this.maybe(this.pick(["pending", "pending", "in_progress", "completed"])),
      activeForm: this.maybe("at it", 0.2),
    }));
  }

  /** Something that the agent does. */
  item() {
    const chance = this.random();
    if (chance < 0.35) {
      if (!this.reply || this.random() < 0.15) this.reply = `reply ${++this.replies}`;
      return { type: "assistant_message", text: this.text(), messageId: this.hasMessageIds ? this.reply : undefined };
    }
    if (chance < 0.55) return { type: "reasoning", text: this.text() };
    if (chance < 0.75) {
      if (!this.calls || this.random() < 0.5) this.calls += 1;
      return this.call(`call/${Math.max(1, this.calls - this.pick([0, 0, 1]))}`);
    }
    return this.pick([
      () => ({ type: "todo", items: this.todos() }),
      () => ({ type: "todo", items: this.todos() }),
      () => ({ type: "error", message: "broken" }),
      () => ({ type: "notification", level: this.pick(["info", "warning", "error"]), message: "note" }),
      () => ({
        type: "compaction", status: this.pick(["loading", "completed"]), trigger: this.maybe(this.pick(["auto", "manual"])),
        preTokens: this.maybe(100),
      }),
      () => ({ type: "plugin", id: this.pick(["p", "q"]), pluginId: "plug", kind: "k", version: 1, data: { n: this.minute } }),
    ])();
  }

  switch() {
    const [fromProvider, toProvider] = this.pick([["claude", "codex"], ["codex", "claude"]]);
    if (this.random() < 0.7) this.provider = toProvider;
    return {
      type: "provider_switch", fromProvider, toProvider, fromModel: this.maybe(this.pick([null, "m"])),
      context: { includedItems: 1, truncated: false, charCount: 1, budgetChars: 2 },
    };
  }

  metrics() {
    return this.maybe([{ label: "Cost", value: this.pick(["1", "2"]), tone: this.maybe("warning", 0.2) }], 0.7);
  }

  /** Writes it down as the daemon does, and gives what it tells its clients. */
  async tell(item, turnMetrics) {
    const timestamp = this.now();
    const turnId = this.turn?.id;
    const entry = { item: sent(item), provider: this.provider, timestamp, turnId, turnMetrics };
    const [{ row, epoch }] = (await this.timeline.append(this.scope, [entry])).commits;
    const event = { type: "timeline", provider: this.provider, item: row.item, turnId, turnMetrics };
    return { event, timestamp, epoch, seq: row.seq };
  }

  async rewind() {
    const { rows, head } = await this.timeline.readPrompts(this.scope);
    const prompts = rows.filter((row) => row.item.messageId && row.seq > head.activeSegmentStartSeq);
    if (prompts.length === 0) return;
    try {
      const intent = await this.timeline.beginRewind(this.scope, this.pick(prompts).item.messageId);
      await this.timeline.recordRewindCut(this.scope, intent.id, { kind: "at_target" });
      const { retirement, epoch } = await this.timeline.completeRewind(this.scope, intent.id);
      return { event: { type: "rewind", retireFromSeq: retirement.retireFromSeq }, timestamp: this.now(), epoch, seq: retirement.seq };
    } catch {
      const { rewind } = await this.timeline.describe(this.scope);
      if (rewind) await this.timeline.abandonRewind(this.scope, rewind.id);
    }
  }

  async page(request) {
    const { mergeWindow, ...options } = request;
    const page = await this.timeline.fetch(this.scope, options);
    const cursor = (seq) => (seq === null ? null : { epoch: page.epoch, seq });
    return sent({
      requestId: "1", agentId: this.scope.agentId, agent: null, direction: request.direction, projection: "projected",
      epoch: page.epoch, reset: page.reset, staleCursor: page.staleCursor, gap: page.gap, window: page.window,
      startCursor: cursor(page.startSeq), endCursor: cursor(page.endSeq), hasOlder: page.hasOlder,
      hasNewer: page.hasNewer, mergeWindow, retirements: page.retirements,
      activeSegmentStartSeq: page.activeSegmentStartSeq, error: null,
      entries: page.rows.map((row) => ({
        provider: row.provider ?? this.provider, item: row.item, timestamp: row.timestamp, seqStart: row.seqStart,
        seqEnd: row.seqEnd, sourceSeqRanges: row.sourceSeqRanges, turnMetrics: row.turnMetrics, turnId: row.turnId,
        collapsed: row.collapsed,
      })),
    });
  }
}

/** A row in the words of the port. */
export function plain(item) {
  const own = {
    kind: item.kind, id: item.id, turn: item.turnId, time: item.timestamp.getTime(), metrics: item.turnMetrics,
    at: item.timelineCursor && [item.timelineCursor.epoch, item.timelineCursor.anchorSeq, item.timelineCursor.seq],
  };
  const { kind, id, turnId, timestamp, turnMetrics, timelineCursor, ...rest } = item;
  if (kind === "thought") return sent({ ...own, text: item.text, isStreaming: item.status === "loading" });
  if (kind === "tool_call") return sent({ ...own, ...item.payload.data });
  if (kind === "user_message") {
    return sent({ ...own, ...rest, images: item.images?.map(({ storageType, ...image }) => image) });
  }
  return sent({ ...own, ...rest });
}

export const coverageOf = (cursor) => cursor && {
  epoch: cursor.epoch, start: cursor.startSeq, end: cursor.endSeq, segment: cursor.activeSegmentStartSeq,
  islands: (cursor.retainedRanges ?? []).map((one) => [one.startSeq, one.endSeq, one.hasOlder ?? null]),
};
