// A plugin with a provider that puts any entry in a timeline. A prompt that starts with SHOW is followed by a JSON list
// of entries. `child` puts an entry in the timeline of a child agent instead. The conversation can be rewound.

type Fields = Record<string, unknown>;

interface Input extends Fields {
  type: string;
  requestId?: string;
  sessionId: string;
}

interface Shown {
  child?: string;
  item: Fields;
}

const CAPABILITIES = [
  "prompt.message",
  "session.persistence",
  "session.revert.conversation",
  "session.subsession",
];

/** All entries of each conversation, also after its session closed. */
const conversations = new Map<string, Shown[]>();

function connect() {
  const listeners = new Set<(event: Fields) => void>();
  const emit = (event: Fields) => listeners.forEach((listener) => listener(event));
  const open = new Map<string, { id: string; cwd: unknown; children: Set<string> }>();
  let ids = 0;

  function show(sessionId: string, { child, item }: Shown): void {
    const session = open.get(sessionId);
    if (!session) return;
    if (!child) return emit({ type: "timeline.item", sessionId, item });
    const childId = `${sessionId}-${child}`;
    if (!session.children.has(childId)) {
      session.children.add(childId);
      emit({
        type: "session.opened",
        sessionId: childId,
        parentSessionId: sessionId,
        capabilities: [],
        restoration: "parent",
        title: "Child",
        cwd: session.cwd,
      });
      emit({ type: "session.turn", sessionId: childId, turnId: `${childId}-turn`, state: "started" });
    }
    emit({ type: "timeline.item", sessionId: childId, item });
  }

  const receive: Record<string, (input: Input) => void> = {
    catalog: ({ requestId }) => {
      const catalog = { models: [{ id: "default", label: "Default" }], modes: [], defaultModel: "default" };
      emit({ type: "catalog", requestId, catalog });
    },
    sessions: ({ requestId }) => emit({ type: "sessions", requestId, sessions: [] }),
    "session.open": ({ requestId, sessionId, config, persistence, history }) => {
      const saved = persistence as { version: number; data: { id: string } } | undefined;
      const id = saved?.data.id ?? sessionId;
      const { cwd } = config as Fields;
      const items = conversations.get(id) ?? [];
      conversations.set(id, items);
      open.set(sessionId, { id, cwd, children: new Set() });
      emit({
        type: "session.opened",
        requestId,
        sessionId,
        capabilities: CAPABILITIES,
        restoration: "core",
        persistence: { version: 1, data: { id } },
        cwd,
      });
      if (history === "replay") items.forEach((shown) => show(sessionId, shown));
      emit({ type: "session.ready", requestId, sessionId });
    },
    "session.prompt": ({ sessionId, prompt }) => {
      const session = open.get(sessionId);
      if (!session) return;
      const { clientMessageId, input } = prompt as { clientMessageId: string; input: { content: Fields[] } };
      const text = input.content.map((part) => part.text ?? "").join("");
      const items = conversations.get(session.id) ?? [];
      const turnId = `turn-${ids++}`;
      const add = (shown: Shown) => {
        items.push(shown);
        show(sessionId, shown);
      };
      add({
        item: { type: "user_message", id: `user-${turnId}`, text, clientMessageId, revertToken: items.length },
      });
      emit({ type: "session.prompt_result", sessionId, clientMessageId, result: { type: "turn", turnId } });
      emit({ type: "session.turn", sessionId, turnId, state: "started" });
      if (text.startsWith("SHOW ")) (JSON.parse(text.slice("SHOW ".length)) as Shown[]).forEach(add);
      emit({ type: "session.turn", sessionId, turnId, state: "completed" });
    },
    "session.revert": ({ requestId, sessionId, token }) => {
      conversations.get(open.get(sessionId)?.id ?? "")?.splice(Number(token));
      emit({ type: "request.completed", requestId });
    },
    "session.close": ({ requestId, sessionId }) => {
      open.delete(sessionId);
      emit({ type: "session.closed", sessionId });
      emit({ type: "request.completed", requestId });
    },
  };

  return {
    version: 1,
    capabilities: CAPABILITIES,
    async send(input: Input): Promise<void> {
      const answer = receive[input.type];
      queueMicrotask(() => (answer ? answer(input) : emit({ type: "request.completed", requestId: input.requestId })));
    },
    onEvent(listener: (event: Fields) => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async close(): Promise<void> {
      listeners.clear();
    },
  };
}

export default function contribute(server: { registerProvider(provider: object): void }) {
  server.registerProvider({ id: "timeline-items", label: "Timeline items", connect: async () => connect() });
  return () => {};
}
