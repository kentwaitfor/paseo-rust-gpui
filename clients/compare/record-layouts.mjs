// Writes down how the original app keeps the tabs of workspaces after random stories, and which tabs it
// has again after its next start, for the tests of paseo-workspaces. That code is in no package, so this
// needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-layouts.mjs <clone> [--stories 80] [--seed 1] > ../paseo-workspaces/tests/original-layouts.jsonl

import { createRequire, registerHooks } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parityURL = new URL("../../parity/package.json", import.meta.url).href;
const parity = createRequire(parityURL);
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
const zod = pathToFileURL(protocol.resolve("zod")).href;
const invariant = "data:text/javascript,export default (truth, text) => { if (!truth) throw new Error(text); }";
// Names the empty tab that a workspace starts with. The real one comes with the whole chat.
const names = "data:text/javascript,let count = 0; export const generateMessageId = () => `new_${++count}`;";
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@getpaseo/protocol/")) return next(name, { ...context, parentURL: parityURL });
    if (name === "zod") return { url: zod, shortCircuit: true };
    if (name === "tiny-invariant") return { url: invariant, shortCircuit: true };
    if (name === "@/types/stream") return { url: names, shortCircuit: true };
    const from = name.startsWith("@/") ? path.join(app, name.slice(2)) : name.startsWith(".") && path.resolve(path.dirname(new URL(context.parentURL).pathname), name);
    const file = from && ["", ".ts", ".tsx", "/index.ts"].map((end) => from + end).find((file) => path.extname(file) && existsSync(file));
    return file ? { url: pathToFileURL(file).href, shortCircuit: true } : next(name, context);
  },
});
const layouts = await import(pathToFileURL(path.join(app, "stores/workspace-layout-actions.ts")).href);
const { WorkspaceLayoutPersistedStateSchema: schema } = await import(pathToFileURL(path.join(app, "stores/workspace-layout-storage.ts")).href);

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const explorerSidebarPaneId = layouts.EXPLORER_SIDEBAR_PANE_ID;
const ids = ["a", "b", "c", "d", "e"];
const agent = (id) => ({ kind: "agent", agentId: id });
const terminal = (id) => ({ kind: "terminal", terminalId: id });
// Some come from another agent, whose setup they take over.
const setups = {
  c: { provider: "mock", cwd: "/there", modeId: null, model: "small", thinkingOptionId: null, providerOptions: {} },
  d: { provider: " mock ", cwd: "/there ", modeId: "ask", model: " ", thinkingOptionId: "high", providerOptions: { fast: true }, systemPrompt: " Be kind. " },
  e: { provider: "mock", cwd: " ", modeId: null, model: null, thinkingOptionId: null, providerOptions: {} },
};
const draft = (id) => ({ kind: "draft", draftId: `draft_${id}`, ...(setups[id] && { setup: setups[id] }) });
const plain = (target) => (target.kind === "agent" ? `agent_${target.agentId}` : target.kind === "terminal" ? `terminal_${target.terminalId}` : target.kind === "file" ? `file_${target.path}` : target.draftId);
const allTabs = (layout) => layouts.collectAllTabs(layout.root);
const tabId = (layout, target) => allTabs(layout).find((tab) => plain(tab.target) === plain(target))?.tabId ?? plain(target);
const some = () => pick([agent, terminal, draft, file])(pick(ids));
const file = (id) => {
  const lineStart = random() < 0.5 ? 1 + Math.floor(random() * 3) : undefined;
  const lineEnd = lineStart && random() < 0.5 ? lineStart + Math.floor(random() * 3) : undefined;
  return { kind: "file", path: `src/${id}.rs`, ...(lineStart && { lineStart }), ...(lineEnd && { lineEnd }) };
};

// As the store does it before it writes.
const written = (layout) => layouts.stripEphemeralTabsFromLayout(layouts.normalizeLayout(layout));
const open = (layout, name, target) =>
  layouts[name]({ layout, target, now: 0, placement: layouts.FOCUSED_PANE_PLACEMENT, explorerSidebarPaneId })?.layout ?? layout;

function step(layout) {
  const kind = pick(["go", "go", "terminals", "select", "close", "started"]);
  if (kind === "started") {
    // The agent of a draft, which has no tab yet.
    const has = (target) => allTabs(layout).some((tab) => plain(tab.target) === plain(target));
    const started = pick(ids.filter((id) => has(draft(id)) && !has(agent(id))));
    if (!started) return step(layout);
    const target = agent(started);
    const { draftId } = draft(started);
    const createTabId = () => plain(target);
    return [{ started: [draftId, started] }, layouts.replaceTabTargetInLayout({ layout, tabId: draftId, target, createTabId }).layout];
  }
  if (kind === "go") {
    const target = some();
    return [{ go: target }, open(layout, "revealTargetInLayout", target)];
  }
  if (kind === "terminals") {
    const some = ids.filter(() => random() < 0.4);
    return [{ terminals: some }, some.reduce((layout, id) => open(layout, "openTabInLayoutBackground", terminal(id)), layout)];
  }
  const target = some();
  const change = kind === "select" ? layouts.focusTabInLayout : layouts.closeTabInLayout;
  return [{ [kind]: target }, change({ layout, tabId: tabId(layout, target), explorerSidebarPaneId }) ?? layout];
}

/** The tab of a draft keeps its name when it becomes the agent's. The port names it as any other of an agent. */
function renamed(layout) {
  const own = allTabs(layout).filter((tab) => tab.target.kind === "agent" && tab.tabId !== plain(tab.target));
  return own.reduce((text, tab) => text.replaceAll(`"${tab.tabId}"`, `"${plain(tab.target)}"`), JSON.stringify(layout));
}

/** Puts tabs beside each other, as a user of the original can. */
function split(layout, count) {
  const tab = pick(layouts.collectAllTabs(layout.root).filter((tab) => ["agent", "terminal", "draft", "file"].includes(tab.target.kind)));
  if (!tab) return layout;
  const pane = pick(layouts.collectAllPanes(layout.root));
  const position = pick(["left", "right", "top", "bottom"]);
  const input = { layout, tabId: tab.tabId, targetPaneId: pane.id, position, maxTreeDepth: 5 };
  return layouts.splitPaneInLayout({ ...input, createNodeId: (prefix) => `${prefix}_${count}` })?.layout ?? layout;
}

for (let count = Number(values.stories); count > 0; count--) {
  let layout = layouts.createWorkspaceLayoutWithExplorerSidebar();
  const steps = [];
  for (let left = 1 + Math.floor(random() * 8); left > 0; left--) {
    const [told, next] = step(layout);
    layout = next;
    steps.push(told);
  }
  layout = JSON.parse(renamed(layout));
  const kept = JSON.parse(JSON.stringify(written(layout), (name, value) => (name === "createdAt" ? 0 : value)));
  let beside = layout;
  for (let at = 0; at < 3; at++) beside = split(beside, at);
  beside = JSON.parse(JSON.stringify(written(beside), (name, value) => (name === "createdAt" ? 0 : value)));
  schema.parse({ layoutByWorkspace: { kept, beside } });

  const again = layouts.restoreWorkspaceLayout(beside, explorerSidebarPaneId);
  const own = new Set(layouts.collectAllPanesIncludingHidden(again.root).filter((pane) => pane.id !== explorerSidebarPaneId).flatMap((pane) => pane.tabIds));
  const tabs = layouts.collectAllTabs(again.root).filter((tab) => own.has(tab.tabId) && tab.target.kind !== "new_tab");
  const selected = layouts.findPaneById(again.root, again.focusedPaneId)?.focusedTabId;
  const restored = { open: tabs.map((tab) => tab.tabId), selected: tabs.find((tab) => tab.tabId === selected)?.tabId ?? null };
  console.log(JSON.stringify({ steps, kept, beside, restored }));
}
