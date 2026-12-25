// Gives random chats to the part of the original app that decides what a chat shows, and writes down
// what it says. The Rust client has to say the same: see paseo-chat/tests/shown.rs.
//
//   node record-shown.mjs <Paseo's source, at the version of the port> <file> [--chats 100] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { plain, sent } from "./chats.mjs";
import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { chats: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { createStreamPresentation } from "@/agent-stream/presentation";
  export { layoutStream } from "@/agent-stream/layout";
  export { createStreamStrategy } from "@/agent-stream/strategy";
  export { resolveAssistantTurnForkBoundary } from "@/agent-stream/turn-boundary";
  export { deriveStreamTurnTiming } from "@/timeline/turn-time";
  export { useOverviewSummaryLabel } from "@/tool-calls/detail-level/overview/label";
`, {
  react: "export const useMemo = (make) => make();",
  "react-i18next": `
    import { en } from "@/i18n/resources/en";
    const find = (key) => key.split(".").reduce((found, part) => found[part], en);
    const t = (key, all = {}) => find(key).replace(/{{(\\w+)}}/g, (_, name) => all[name]);
    export const useTranslation = () => ({ t });
  `,
});
/** What the desktop, the phone and the browser have in common. */
const strategy = app.createStreamStrategy({
  orderTailReverse: false, orderHeadReverse: false, assistantTurnTraversalStep: -1, historyLiveBoundaryEdge: "last",
  liveHeadHistoryBoundaryEdge: "first", frameChildOrder: "content-then-footer",
});

const TOOLS = [
  "Bash", "Read", "speak", " Speak ", "ExitPlanMode", "plan_approval", "WebSearch", "web_search", "my.llm_context", "myweb_search",
  "mcp__paseo__create_agent", "mcp__paseo_dev__list_agents", "mcp__other__create_agent", "paseo.create_agent", "paseo_run_all",
  "paseo.speak", "paseo_speak", "paseo__x", "paseo.", "mcp__paseo__new-kind_of.tool", "mcp__paseo__a__b", "PASEO.Kill_Agent",
  "agent_message", "agent_finished", "heartbeat",
];
const SPOKEN = [
  "<spoken-input> hi </spoken-input>", "\n<spoken-input>a</spoken-input>b</spoken-input> ", "say <spoken-input>a</spoken-input>",
  "<spoken-input>a</spoken-input>\n<instruction>This message was spoken by the user. Be kind.</instruction>\n",
  "<spoken-input>a</spoken-input><instruction>Other</instruction>", "<spoken-input>a",
];

function chat(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  /** Older daemons don't number turns. */
  const numbered = pick([1, 1, 1, 0.7, 0]);
  let time = Date.UTC(2026, 0, 1);
  let seq = 0;
  let turns = 0;
  let turn;
  const path = () => pick(["/a", "/b", "/c"]);
  const detail = () => pick([
    () => ({ type: "shell", command: "ls" }), () => ({ type: "read", filePath: path() }),
    () => ({ type: "edit", filePath: path() }), () => ({ type: "write", filePath: path() }),
    () => ({ type: "search", query: "q" }), () => ({ type: "fetch", url: "https://example.com" }),
    () => ({ type: "plan", text: "do" }), () => ({ type: "unknown", input: { a: 1 }, output: null }),
  ])();
  const contents = {
    user_message: () => ({ text: random() < 0.2 ? pick(SPOKEN) : "do it", messageId: maybe("m") }),
    assistant_message: () => ({ text: `reply ${seq}`, messageId: maybe("r") }),
    thought: () => ({ text: "hm", status: pick(["ready", "ready", "loading"]) }),
    tool_call: () => {
      const status = pick(["completed", "completed", "completed", "running", "failed", "canceled"]);
      const event = pick(["message", "message", "finished", "errored", "permission-required", "closed"]);
      return { payload: { source: "agent", data: {
        provider: "claude", callId: `call ${seq}`, name: random() < 0.5 ? "Bash" : pick(TOOLS), status, detail: detail(),
        error: status === "failed" ? "bad" : null,
        mcp: maybe({ server: pick(["paseo", "paseo_x", "other"]), tool: pick(["Create_Agent", "speak", "newer.one"]) }, 0.1),
        agentMessage: maybe({ event, sender: { id: "x", title: maybe("Helper") }, text: "hello" }, 0.05),
      } } };
    },
    todo_list: () => ({ provider: "claude", items: [{ text: "a", completed: false }], activity: { type: "created", count: 1 } }),
    notification: () => ({ sourceType: "notification", level: "info", message: "note" }),
    compaction: () => ({ status: "completed" }),
    provider_switch: () => ({ fromProvider: "claude", toProvider: "codex", context: {
      includedItems: 1, truncated: false, charCount: 1, budgetChars: 2,
    } }),
    plugin: () => ({ pluginId: "plug", pluginItemId: "p", itemKind: "k", version: 1, data: {} }),
  };
  const kinds = [
    ...Array(3).fill("user_message"), ...Array(4).fill("assistant_message"), ...Array(4).fill("thought"),
    ...Array(9).fill("tool_call"), "todo_list", "notification", "compaction", "provider_switch", "plugin",
  ];
  const rows = Array.from({ length: Math.floor(random() ** 2 * 40) }, () => {
    const kind = pick(kinds);
    seq += 1;
    time += pick([0, 1, 1500, 60_000, 60_000, -5]);
    // Some prompts go to the turn that runs.
    if (kind === "user_message" ? random() < 0.8 : random() < 0.04) turns += 1;
    turn = random() < numbered ? `turn ${turns}` : undefined;
    return {
      kind, id: `row ${seq}`, ...(turn && { turnId: turn }), timestamp: new Date(time), ...contents[kind](),
      ...(random() < 0.9 && { timelineCursor: { epoch: random() < 0.95 ? "e" : "f", anchorSeq: seq - pick([0, 0, 2]), seq: seq + pick([0, 0, 3]) } }),
      ...(random() < 0.1 && { turnMetrics: [{ label: "Cost", value: `${seq}` }] }),
    };
  });

  const looks = Array.from({ length: 4 }, () => {
    const live = maybe(Math.floor(random() * Math.min(8, rows.length + 1)), 0.7) ?? 0;
    const tail = rows.slice(0, rows.length - live);
    const head = rows.slice(rows.length - live);
    const runs = random() < 0.6;
    const turnId = runs ? pick([rows.at(-1)?.turnId, rows.at(-1)?.turnId, tail.at(-1)?.turnId, "other", null]) ?? null : null;
    const startedAt = runs && random() < 0.7 ? new Date(time) : null;
    const hosts = rows.filter(({ kind }) => kind === "user_message" || kind === "tool_call").map(({ id }) => id);
    const some = (chance) => new Set(hosts.filter(() => random() < chance));
    const [opened, kept] = [some(pick([0, 0.5])), some(pick([0, 0, 0.3]))];
    const around = {
      display: pick(["full", "collapseToolCalls", "collapseTurns", "collapseTurns", "collapseTurns"]),
      autoExpandReasoning: random() < 0.2, isTurnActive: runs, hasPendingPermission: random() < 0.2,
    };
    const shown = app.createStreamPresentation()({
      ...around, tail, head, transform: undefined, activeTurnId: turnId, expandedTurnHostIds: opened, unfoldedTurnHostIds: kept,
    });
    const timing = app.deriveStreamTurnTiming({
      isTurnActive: runs, activeTurnStartedAt: startedAt, tail: shown.tail, head: shown.head,
    });
    const layout = app.layoutStream({
      strategy, isTurnActive: runs, history: shown.tail, liveHead: shown.head, timingByItemId: timing.byItemId,
    });
    const { nestedItemIds, liveTurn } = shown.turns;
    /** Up to where a fork goes, for a daemon that takes rows and for an older one. */
    const forks = ({ items, startIndex }, nextTurnCursor) => [true, false].map((supportsTimelineCursor) => {
      const at = app.resolveAssistantTurnForkBoundary({ items, startIndex, supportsTimelineCursor, nextTurnCursor });
      return at?.boundaryCursor ? [at.boundaryCursor.epoch, at.boundaryCursor.seq] : at?.boundaryMessageId ?? null;
    });
    const footer = (host, next) => host && {
      forks: forks(host, next),
      id: host.itemId, ended: host.timing?.completedAt.getTime(), took: host.timing?.durationMs, metrics: host.turnMetrics,
      copies: host.items[host.startIndex].kind === "assistant_message"
        ? strategy.collectAssistantResponseContent(host.items, host.startIndex) : undefined,
    };
    const placed = ({ item, ...at }) => {
      const group = shown.groupsByHostId.get(item.id);
      const isNested = nestedItemIds.has(item.id);
      const work = item.kind === "turn_summary" ? item.tools : group?.summary;
      const { kind, id, turn, time, metrics, at: position, text, sender, isStreaming, name, detail } = plain(item);
      return {
        kind: group ? "group" : kind, id, turn, time, metrics, at: position,
        ...(!group && { text, sender, isStreaming, name, detail }), isOpen: item.expanded,
        calls: group?.run.calls.map(({ id }) => id), isRunning: group?.isLoading, host: item.hostId,
        sentence: work && app.useOverviewSummaryLabel(work), hasThoughts: work && work.thoughtCount,
        gap: at.gapBelow, footer: footer(at.completedFooter, at.belowItem?.timelineCursor), isClose: at.assistantSpacing === "compactBottom",
        isFirst: at.isFirstInUserGroup, isLast: at.isLastInUserGroup, isLastStep: at.isLastInToolSequence,
        isLive: at.phase === "streaming",
        indent: isNested ? (at.belowItem && nestedItemIds.has(at.belowItem.id) ? "nested" : "lastNested")
          : item.kind === "turn_summary" && item.expanded ? "opened" : "none",
      };
    };
    const standIns = rows.map(({ id }) => [id, shown.readingRowReplacements.get(id)]).filter(([, id]) => id);
    return {
      live, ...around, turn: runs ? { id: turnId, started: startedAt?.getTime() } : undefined, opened: [...opened], kept: [...kept],
      shown: {
        settled: layout.history.map(placed), live: layout.liveHead.map(placed), footer: footer(layout.auxiliaryTurnFooter),
        runningSince: timing.runningStartedAt?.getTime(), liveTurn: liveTurn ?? undefined, standIns,
      },
    };
  });
  return sent({ seed, rows: rows.map(plain), looks });
}

const chats = Array.from({ length: Number(values.chats) }, (_, index) => chat(Number(values.seed) * 100_000 + index));
writeFileSync(file, chats.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${chats.length} chats, ${chats.flatMap(({ rows }) => rows).length} rows`);
