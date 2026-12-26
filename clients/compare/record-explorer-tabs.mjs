// Writes down what the original app does with tabs in the explorer and in the panes beside it, in random stories
// for the tests of paseo-workspaces. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-explorer-tabs.mjs <clone> [--stories 120] [--seed 1] > ../paseo-workspaces/tests/original-explorer-tabs.jsonl

import { registerHooks } from "node:module";
import { parseArgs } from "node:util";

import { appOf } from "./app-source.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "120" }, seed: { type: "string", default: "1" } },
});
const workspaceKey = "host:here";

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
  "zustand/middleware": "export const persist = (make, options) => ((globalThis.kept = options), make);",
  "@/constants/layout": "export const supportsDesktopPaneSplits = () => true;",
  "@/shell-layout/layout-mode": `export const resolveInitialWorkspaceLayoutMode = () => "split-panes";`,
  // Without plugins, only the kind of a tab counts.
  "@/plugins/workspace-panels/locations":
    "export const panelTargetSupportsHostForWorkspaceKey = (_, target, host) => globalThis.supportsHost(target.kind, host);",
  "@/panels/panel-instance-attributes": "export const getWorkspacePanelAttributes = () => ({ modified: false });",
  "@/stores/session-store": "export const useSessionStore = { getState: () => ({ sessions: {} }) };",
  "@/stores/panel-store":
    "export const selectIsCompactFileExplorerOpen = null; export const usePanelStore = { getState: () => ({ showMobileAgent() {}, showMobileFileExplorer() {} }) };",
};
registerHooks({ resolve: (name, context, next) => (name in parts ? module(parts[name]) : next(name, context)) });
globalThis.supportsHost = (await load("panels/panel-manifest.ts")).panelSupportsHost;
const { useWorkspaceLayoutStore, selectExplorerSidebarPaneId } = await load("stores/workspace-layout-store.ts");
const layouts = await load("stores/workspace-layout-actions.ts");
const explorer = await load("workspace-tabs/explorer-sidebar.ts");
const supporting = await load("workspace-tabs/open-supporting-view.ts");
const { revealWorkspaceTab } = await load("workspace-tabs/navigation.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const some = () =>
  pick([
    () => ({ kind: "agent", agentId: pick(["a", "b"]) }),
    () => ({ kind: "terminal", terminalId: pick(["x", "y"]) }),
    () => ({ kind: "file", path: `src/${pick(["a", "b"])}.rs` }),
    () => ({ kind: "setup", workspaceId: "here" }),
    () => ({ kind: pick(["files", "changes_tree", "pull_request"]) }),
  ])();
const own = () => useWorkspaceLayoutStore.getState();
const explorerPaneId = () => selectExplorerSidebarPaneId(own(), workspaceKey);
const layout = () => own().layoutByWorkspace[workspaceKey];
const panes = () => layouts.collectAllPanes(layout().root).filter((pane) => pane.id !== explorerPaneId());
const docked = () => layouts.findPaneById(layout().root, explorerPaneId());
const tabs = () => [...panes(), docked()].flatMap((pane) => pane.tabs);

/** New tabs have random IDs, so they get numbers in the order in which they come. */
const news = new Map();
const told = (tab) => {
  if (tab.target.kind !== "new_tab") return tab.target;
  if (!news.has(tab.tabId)) news.set(tab.tabId, news.size);
  return { kind: "new_tab", number: news.get(tab.tabId) };
};
const nameOf = (tab) => {
  const { kind, agentId, terminalId, path, number } = told(tab);
  return [kind, agentId ?? terminalId ?? path ?? number].filter((part) => part !== undefined).join("_");
};
const nameOfId = (id) => {
  const tab = tabs().find((tab) => tab.tabId === id);
  return tab ? nameOf(tab) : null;
};

const seen = () => {
  const row = (pane) => ({ tabs: pane.tabs.map(nameOf), selected: nameOfId(pane.focusedTabId) });
  const isThere = (id) => tabs().some((tab) => tab.tabId === id);
  const parents = Object.entries(layout().parentTabIdByTabId ?? {}).filter((pair) => pair.every(isThere));
  return {
    panes: panes().map(row),
    focused: panes().findIndex((pane) => pane.id === layout().focusedPaneId),
    explorer: row(docked()),
    isOpen: docked().hidden !== true,
    parents: Object.fromEntries(parents.map(([child, parent]) => [nameOfId(child), nameOfId(parent)])),
  };
};

const open = (target, more = {}) => {
  const tabId = own().openTab({ workspaceKey, target, intent: "reveal", ...more });
  revealWorkspaceTab(workspaceKey, tabId);
};

/** Where each tab was when it closed last, as `captureTabSnapshot` keeps it. */
const closed = new Map();

/** What the user did, after it is done. The explorer is the pane after all others. */
function step() {
  const kind = pick([
    ...["go", "go", "goFrom", "goIn", "new", "view", "request", "found", "toggle", "terminals", "takeOver"],
    ...["select", "select", "close", "close", "close", "reopen", "closePane", "move", "move", "move", "drop", "drop", "splitWith", "split"],
  ]);
  const all = [...panes(), docked()];
  const at = Math.floor(random() * (random() < 0.5 ? all.length : 1) + (random() < 0.4 ? all.length - 1 : 0)) % all.length;
  const pane = all[at];
  const target = some();
  const tab = pick(tabs());
  const { tabId } = tab;
  const done = { kind, target: told(tab), pane: at };
  const isTree = ["files", "changes_tree"].includes(target.kind);
  // The app asks for a tree only in the explorer, and for nothing in a pane where it can't be.
  if (isTree && ["go", "goFrom"].includes(kind)) return null;
  if (kind === "goIn" && !supportsHost(target.kind, pane.id === explorerPaneId() ? "explorer" : "main")) return null;
  switch (kind) {
    case "go":
      open(target);
      return { kind, target };
    case "goFrom":
      open(target, { parentTabId: tabId });
      return { kind, target, parent: done.target };
    case "goIn":
      open(target, { placement: { mode: "pane", paneId: pane.id } });
      return { kind, target, pane: at };
    case "new":
      own().openTab({ workspaceKey, target: { kind: "new_tab" }, intent: "new", placement: { mode: "pane", paneId: pane.id } });
      return { kind, pane: at };
    case "view": {
      const view = pick(["files", "changes", "pr"]);
      explorer.openExplorerSidebarView({ isCompact: false, workspaceKey, view });
      return { kind, target: { kind: { files: "files", changes: "changes_tree", pr: "pull_request" }[view] } };
    }
    case "request":
    case "found": {
      const place = pick(["explorer", "main", "side"]);
      const input = { isCompact: false, workspaceKey, destination: place };
      if (kind === "request") supporting.openWorkspacePullRequest(input);
      else supporting.autoOpenWorkspacePullRequest(input);
      return { kind, place };
    }
    case "toggle":
      if (docked().hidden) own().showExplorerSidebar(workspaceKey);
      else own().hideExplorerSidebar(workspaceKey);
      return { kind };
    case "terminals": {
      const ids = ["x", "y"].filter(() => random() < 0.5);
      own().reconcileTabs(workspaceKey, {
        agentsHydrated: false,
        terminalsHydrated: true,
        activeAgentIds: [],
        autoOpenAgentIds: [],
        standaloneTerminalIds: ids,
      });
      return { kind, ids };
    }
    case "select":
      own().focusTab(workspaceKey, tabId);
      break;
    case "takeOver": {
      const isThere = tabs().some((other) => nameOf(other) === nameOf({ target }));
      const dock = docked().tabIds.includes(tabId) ? "explorer" : "main";
      if (isThere || !supportsHost(target.kind, dock)) return null;
      own().replaceTab(workspaceKey, tabId, target);
      return { kind, target: done.target, by: target };
    }
    case "close": {
      const from = all.find((pane) => pane.tabIds.includes(tabId));
      const atIndex = from.tabIds.indexOf(tabId);
      if (tab.target.kind !== "new_tab") closed.set(nameOf(tab), { target: tab.target, paneId: from.id, afterTabId: from.tabIds[atIndex - 1], atIndex });
      own().closeTab(workspaceKey, tabId);
      break;
    }
    case "reopen": {
      // As `restoreEntry` does it.
      const entry = pick([...closed.values()]);
      if (!entry) return null;
      const { target, paneId, afterTabId, atIndex } = entry;
      const host = paneId === explorerPaneId() ? "explorer" : "main";
      if (!layouts.findPaneById(layout().root, paneId) || !supportsHost(target.kind, host)) {
        own().openTab({ workspaceKey, target, intent: "reveal" });
      } else {
        const placement = { mode: "pane", paneId };
        own().openTab({ workspaceKey, target, intent: "reveal", placement, insertionPosition: { afterTabId, atIndex } });
        if (host === "explorer") own().showExplorerSidebar(workspaceKey);
      }
      return { kind, target };
    }
    case "closePane":
      if (at !== all.length - 1) return null;
      own().closePane(workspaceKey, pane.id);
      return { kind, pane: at };
    case "move":
      // The app moves no tab to where it is.
      if (pane.tabIds.includes(tabId)) return null;
      own().moveTabToPane(workspaceKey, tabId, pane.id);
      break;
    case "drop": {
      // As the scope for dragging does it: into the row before another tab.
      if (pane.tabIds.length === 0) return null;
      if (!supportsHost(tab.target.kind, pane.id === explorerPaneId() ? "explorer" : "main")) return null;
      const index = Math.floor(random() * pane.tabIds.length);
      const order = pane.tabIds.filter((id) => id !== tabId);
      order.splice(index, 0, tabId);
      if (!pane.tabIds.includes(tabId)) own().moveTabToPane(workspaceKey, tabId, pane.id);
      own().reorderTabsInPane(workspaceKey, pane.id, order);
      return { ...done, index };
    }
    case "splitWith":
      own().splitPane(workspaceKey, { tabId, targetPaneId: pane.id, position: "right" });
      break;
    case "split":
      own().splitPaneEmpty(workspaceKey, { targetPaneId: pane.id, position: "bottom" });
      return { kind, pane: at };
  }
  return done;
}

stories: for (let count = Number(values.stories); count > 0; count--) {
  useWorkspaceLayoutStore.setState({
    layoutByWorkspace: { [workspaceKey]: layouts.createWorkspaceLayoutWithExplorerSidebar() },
    explorerSidebarPaneIdByWorkspace: {},
    sidePaneIdByWorkspace: {},
    paneTabFocusHistoryByWorkspace: {},
    pullRequestTabAutoOpenedByWorkspace: {},
  });
  news.clear();
  closed.clear();
  const begin = seen();
  const steps = [];
  const terminalsBeside = () => docked().tabs.filter((tab) => tab.target.kind === "terminal").length;
  for (let left = 4 + Math.floor(random() * 24); left > 0; left--) {
    const before = terminalsBeside();
    const done = step();
    // The original can lose its last pane to the explorer, and shows nothing there until the next start. The port
    // keeps one, so such a story is left out.
    // It also loses the explorer that way. The next one starts with a new tab, which the port has there at once.
    if (panes().length === 0 || !docked()) continue stories;
    // If the last tab of the last pane closes by itself and was opened from the explorer, terminals that come at the
    // same moment go there. In the port they come to the panes as always.
    if (done?.kind === "terminals" && terminalsBeside() > before) continue stories;
    if (done) steps.push({ ...done, seen: seen() });
  }
  const kept = JSON.parse(JSON.stringify(globalThis.kept.partialize(own())));
  useWorkspaceLayoutStore.setState(globalThis.kept.merge(kept, own()));
  news.clear();
  console.log(JSON.stringify({ begin, steps, restored: seen() }));
}
