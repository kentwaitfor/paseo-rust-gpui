// Writes down in which pane the original app opens files, changes and agents, with and without the pane that
// stays at the side, in random stories for the tests of paseo-workspaces. That code is in no package, so this
// needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-side-pane.mjs <clone> [--stories 80] [--seed 1] > ../paseo-workspaces/tests/original-side-pane.jsonl

import { registerHooks } from "node:module";
import { parseArgs } from "node:util";

import { appOf } from "./app-source.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});
const workspaceKey = "host:here";

/** The tabs with something that is not saved yet. The story sets it. */
const unsaved = (globalThis.unsaved = new Set());
const load = appOf(positionals[0]);
const module = (text) => ({ url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true });
const parts = {
  react: "export const useEffect = null, useLayoutEffect = null, useState = null;",
  "@react-native-async-storage/async-storage": "export default null;",
  zustand: `export const create = () => (make) => {
    let state;
    const get = () => state;
    const set = (change) => { state = { ...state, ...(typeof change === "function" ? change(state) : change) }; };
    state = make(set, get);
    return { getState: get, setState: set };
  };`,
  "zustand/middleware": "export const persist = (make) => make;",
  "@/shell-layout/layout-mode": `export const resolveInitialWorkspaceLayoutMode = () => "split-panes";`,
  "@/plugins/workspace-panels/locations": "export const panelTargetSupportsHostForWorkspaceKey = () => true;",
  "@/panels/panel-instance-attributes":
    "export const getWorkspacePanelAttributes = (_, tabId) => ({ modified: globalThis.unsaved.has(tabId) });",
  "@/stores/session-store": "export const useSessionStore = { getState: () => ({ sessions: {} }) };",
  // The real one also closes what a phone has over the tabs.
  "./navigation": "export const revealWorkspaceTab = (key, tabId) => { if (tabId) globalThis.focusTab(key, tabId); return tabId; };",
};
registerHooks({ resolve: (name, context, next) => (name in parts ? module(parts[name]) : next(name, context)) });
const { useWorkspaceLayoutStore } = await load("stores/workspace-layout-store.ts");
const layouts = await load("stores/workspace-layout-actions.ts");
const beside = await load("workspace-tabs/open-beside.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
let requests = 0;
const some = () =>
  pick([
    () => ({ kind: "agent", agentId: pick(["a", "b"]) }),
    () => ({ kind: "terminal", terminalId: pick(["x", "y"]) }),
    () => ({ kind: "file", path: `src/${pick(["a", "b", "c"])}.rs` }),
    () => ({ kind: "file", path: `src/${pick(["a", "b", "c"])}.rs`, lineStart: pick([3, 4]) }),
    () => ({ kind: "working_diff" }),
    () => ({ kind: "working_diff", focusPath: pick(["one", "two"]), focusRequestId: ++requests }),
  ])();
/** There can be several tabs with all changes, so those have numbers in the order in which they are read. */
const told = (tab) => {
  if (tab.target.kind !== "working_diff") return tab.target;
  return { ...tab.target, at: tabs().filter((other) => other.target.kind === "working_diff").indexOf(tab) };
};
const nameOf = (tab) => {
  const { kind, agentId, terminalId, path, at, focusPath } = told(tab);
  return `${kind}_${agentId ?? terminalId ?? path ?? at ?? ""}${focusPath ? `_${focusPath}` : ""}`;
};
const rank = (tab) => ({ agent: 0, terminal: 1 })[tab.target.kind] ?? 2;
const isNew = (tab) => tab.target.kind === "new_tab";
const own = () => useWorkspaceLayoutStore.getState();
globalThis.focusTab = own().focusTab;
const layout = () => own().layoutByWorkspace[workspaceKey];
const explorerSidebarPaneId = layouts.EXPLORER_SIDEBAR_PANE_ID;
const panes = () => layouts.collectAllPanes(layout().root).filter((pane) => pane.id !== explorerSidebarPaneId);
const tabs = () => panes().flatMap((pane) => pane.tabs);

/** The parts of each group, and how much of it they take on screen. */
const drawn = (node) => {
  if (node.kind === "pane") return "pane";
  const sizes = layouts.resolveGroupSizes(node.group, own().splitSizesByWorkspace[workspaceKey]?.[node.group.id]);
  return { direction: node.group.direction, parts: node.group.children.map(drawn), sizes };
};

const seen = () => {
  const name = (id) => nameOf(tabs().find((tab) => tab.tabId === id));
  const isThere = (id) => tabs().some((tab) => tab.tabId === id);
  const parents = Object.entries(layout().parentTabIdByTabId ?? {}).filter((pair) => pair.every(isThere));
  const place = (id) => {
    const at = panes().findIndex((pane) => pane.id === id);
    return at < 0 ? null : at;
  };
  return {
    panes: panes().map((pane) => ({ tabs: pane.tabs.map(nameOf), selected: name(pane.focusedTabId) })),
    focused: place(layout().focusedPaneId),
    side: place(own().sidePaneIdByWorkspace[workspaceKey]),
    parents: Object.fromEntries(parents.map(([child, parent]) => [name(child), name(parent)])),
    drawn: drawn(layouts.resolveMainSplitTree(layout().root, explorerSidebarPaneId)),
  };
};

/** What the user did, after it is done. */
function step() {
  const kind = pick(["open", "open", "open", "look", "look", "look", "beside", "beside", "diff", "close", "close", "closePane", "select", "move", "split", "unsaved"]);
  const at = Math.floor(random() * panes().length);
  const pane = panes()[at];
  const target = some();
  const isBeside = random() < 0.5;
  const preferences = { chatFiles: isBeside };
  const parent = random() < 0.7 ? pick(tabs().filter((tab) => !isNew(tab))) : undefined;
  const from = parent && told(parent);
  const open = { workspaceKey, target, source: "chatFiles", preferences };
  const tab = pick(tabs().filter((tab) => !isNew(tab)));
  switch (kind) {
    case "open":
      beside.openPreferredWorkspaceTarget({ ...open, parentTabId: parent?.tabId });
      return { kind, target, isBeside, parent: from };
    case "look":
      beside.openPreferredWorkspacePreview({ ...open, explorerSidebarPaneId, lastMainPaneId: layout().focusedPaneId });
      return { kind, target, isBeside };
    case "beside":
      beside.openWorkspaceTargetBeside({ workspaceKey, target, parentTabId: parent?.tabId });
      return { kind, target, parent: from };
    case "closePane":
      if (panes().length === 1) return null;
      // As the command does it: the tabs one by one, agents and terminals first.
      for (const { tabId } of pane.tabs.toSorted((a, b) => rank(a) - rank(b))) own().closeTab(workspaceKey, tabId);
      own().closePane(workspaceKey, pane.id);
      return { kind, pane: at };
    case "diff":
      own().openTab({ workspaceKey, target: { kind: "working_diff" }, intent: "new", placement: { mode: "pane", paneId: pane.id } });
      return { kind, pane: at };
    case "split":
      own().splitPaneEmpty(workspaceKey, { targetPaneId: pane.id, position: "bottom" });
      return { kind, pane: at };
  }
  if (!tab) return null;
  const done = { kind, target: told(tab), pane: at };
  switch (kind) {
    case "close":
      own().closeTab(workspaceKey, tab.tabId);
      break;
    case "select":
      own().focusTab(workspaceKey, tab.tabId);
      break;
    case "move":
      own().moveTabToPane(workspaceKey, tab.tabId, pane.id);
      break;
    case "unsaved":
      unsaved.add(tab.tabId);
  }
  return done;
}

for (let count = Number(values.stories); count > 0; count--) {
  useWorkspaceLayoutStore.setState({ layoutByWorkspace: {}, sidePaneIdByWorkspace: {}, splitSizesByWorkspace: {}, paneTabFocusHistoryByWorkspace: {} });
  unsaved.clear();
  own().openTab({ workspaceKey, target: { kind: "agent", agentId: "a" }, intent: "reveal" });
  const steps = [];
  for (let left = 4 + Math.floor(random() * 20); left > 0; left--) {
    const done = step();
    // It is gone with its tab.
    for (const id of unsaved) if (!tabs().some((tab) => tab.tabId === id)) unsaved.delete(id);
    // The original can have a file in two tabs. The port can't.
    const names = tabs().filter((tab) => !isNew(tab)).map(nameOf);
    if (new Set(names).size < names.length) break;
    if (done) steps.push({ ...done, seen: seen() });
  }
  console.log(JSON.stringify({ steps }));
}
