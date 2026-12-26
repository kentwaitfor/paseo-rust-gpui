// Writes down where the original app has the tabs of a workspace in random stories with several panes, and
// how it keeps them, for the tests of paseo-workspaces. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-paned-tabs.mjs <clone> [--stories 80] [--seed 1] > ../paseo-workspaces/tests/original-paned-tabs.jsonl

import { parseArgs } from "node:util";

import { appOf } from "./app-source.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});
const load = appOf(positionals[0]);
const layouts = await load("stores/workspace-layout-actions.ts");
const { syncPaneTabFocusHistory } = await load("stores/workspace-tab-focus-policy.ts");
const { WorkspaceLayoutPersistedStateSchema: schema } = await load("stores/workspace-layout-storage.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const explorerSidebarPaneId = layouts.EXPLORER_SIDEBAR_PANE_ID;
const ids = ["a", "b", "c", "d", "e", "f"];
const terminal = (id) => ({ kind: "terminal", terminalId: id });
const some = () => pick([(id) => ({ kind: "agent", agentId: id }), terminal, (id) => ({ kind: "file", path: `src/${id}.rs` })])(pick(ids));
/** What a tab is called here. In the original, some keep the ID of the tab that they replaced. */
const nameOf = (target) => (target.kind === "new_tab" ? `new_${target.number}` : `${target.kind}_${target.agentId ?? target.terminalId ?? target.path}`);

const panesOf = (layout) => layouts.collectAllPanes(layout.root).filter((pane) => pane.id !== explorerSidebarPaneId);
const isNew = (tab) => tab.target.kind === "new_tab";

/** New tabs have random IDs, so they get numbers in the order in which they come. */
let news = new Map();
function told(tab) {
  if (!isNew(tab)) return tab.target;
  if (!news.has(tab.tabId)) news.set(tab.tabId, news.size);
  return { kind: "new_tab", number: news.get(tab.tabId) };
}
const named = (tab) => nameOf(told(tab));

/** What each pane has, in the order in which they are read, and from which tab others were opened. */
const seen = (layout) => {
  const all = layouts.collectAllTabs(layout.root);
  const name = (id) => named(all.find((tab) => tab.tabId === id));
  return {
    panes: panesOf(layout).map((pane) => ({ tabs: pane.tabs.map(named), selected: name(pane.focusedTabId) })),
    focused: panesOf(layout).findIndex((pane) => pane.id === layout.focusedPaneId),
    parents: Object.fromEntries(Object.entries(layout.parentTabIdByTabId ?? {}).map(([child, parent]) => [name(child), name(parent)])),
  };
};

for (let count = Number(values.stories); count > 0; count--) {
  let layout = layouts.createWorkspaceLayoutWithExplorerSidebar();
  news = new Map();
  let history;
  let nodes = 0;
  let renamedTab = null;
  /** Where each tab was when it closed last, as `captureTabSnapshot` keeps it. */
  const closed = new Map();
  const createNodeId = (prefix) => `${prefix}_${++nodes}`;
  const open = (layout, name, target, placement = layouts.FOCUSED_PANE_PLACEMENT, insertionPosition) =>
    layouts[name]({ layout, target, now: 0, placement, insertionPosition, explorerSidebarPaneId, paneFocusHistory: history })?.layout ?? layout;
  const closePane = (layout, paneId) => layouts.closePaneInLayout({ layout, paneId, explorerSidebarPaneId });
  /** As `applySingleTabCloseToLayout` of the store does it. */
  const closeTab = (layout, tab) => {
    const pane = layouts.findPaneContainingTab(layout.root, tab.tabId);
    if (isNew(tab) && pane.tabs.length === 1) return closePane(layout, pane.id);
    return layouts.closeTabInLayout({ layout, tabId: tab.tabId, explorerSidebarPaneId });
  };
  /** As `closePane` of the command does it: the tabs one by one, agents and terminals first. */
  const closeAll = (layout, pane) => {
    const place = (tab) => ({ agent: 0, terminal: 1 })[tab.target.kind] ?? 2;
    const tabs = pane.tabs.toSorted((a, b) => place(a) - place(b));
    for (const tab of tabs) layout = closeTab(layout, tab) ?? layout;
    return closePane(layout, pane.id) ?? layout;
  };
  const idOf = (layout, target) => layouts.collectAllTabs(layout.root).find((tab) => nameOf(tab.target) === nameOf(target)).tabId;
  /** As `attachParentTab` of the store does it. */
  const attach = (layout, child, parent) => {
    if (child === parent) return layout;
    return layouts.normalizeLayout({ ...layout, parentTabIdByTabId: { ...layout.parentTabIdByTabId, [child]: parent } });
  };

  /** What the user did, and the layout after it if that changed anything. */
  function step() {
    const panes = panesOf(layout);
    const at = Math.floor(random() * panes.length);
    const paneId = panes[at].id;
    const tabs = panes.flatMap((pane) => pane.tabs);
    const all = tabs.map((tab) => tab.target);
    const kind = pick(["go", "goIn", "goFrom", "goFrom", "new", "takeOver", "terminals", "select", "close", "close", "reopen", "replace", "split", "splitWith", "splitWith", "move", "move", "order", "focus", "closePane"]);
    const position = pick(["left", "right", "top", "bottom"]);
    switch (kind) {
      case "go": {
        const target = some();
        return [{ kind, target }, open(layout, "revealTargetInLayout", target)];
      }
      case "goFrom": {
        const target = some();
        const parent = pick(tabs);
        const opened = open(layout, "revealTargetInLayout", target);
        const isThere = layouts.collectAllTabs(opened.root).some((tab) => tab.tabId === parent.tabId);
        return [{ kind, target, parent: told(parent) }, isThere ? attach(opened, idOf(opened, target), parent.tabId) : opened];
      }
      case "new": {
        const createTabId = () => `tab_own_${++nodes}`;
        return [{ kind, pane: at }, layouts.createTabInLayout({ layout, target: { kind: "new_tab" }, createTabId, now: 0, placement: { mode: "pane", paneId }, explorerSidebarPaneId }).layout];
      }
      case "goIn": {
        const target = some();
        return [{ kind, target, pane: at }, open(layout, "revealTargetInLayout", target, { mode: "pane", paneId })];
      }
      case "terminals": {
        const some = ids.filter(() => random() < 0.3);
        return [{ kind, ids: some }, some.reduce((layout, id) => open(layout, "openTabInLayoutBackground", terminal(id)), layout)];
      }
      case "reopen": {
        const tab = pick([...closed.values()]);
        if (!tab) return null;
        const { target, paneId, afterTabId, atIndex } = tab;
        // As `resolveReopenPlacement` does it.
        const done = { kind, target };
        if (!layouts.findPaneById(layout.root, paneId)) return [done, open(layout, "revealTargetInLayout", target)];
        return [done, open(layout, "revealTargetInLayout", target, { mode: "pane", paneId }, { afterTabId, atIndex })];
      }
      case "split":
        return [{ kind, pane: at, position }, layouts.splitPaneEmptyInLayout({ layout, targetPaneId: paneId, position, createNodeId, maxTreeDepth: 5 })?.layout];
      case "focus":
        return [{ kind, pane: at }, layouts.focusPaneInLayout({ layout, paneId })];
      case "closePane":
        return [{ kind, pane: at }, panes.length > 1 ? closeAll(layout, panes[at]) : layout];
      case "order": {
        const tabs = [...panes[at].tabs].sort(() => random() - 0.5);
        return [{ kind, pane: at, targets: tabs.map(told) }, layouts.reorderPaneTabsInLayout({ layout, paneId, tabIds: tabs.map((tab) => tab.tabId) })];
      }
    }
    const tab = pick(tabs);
    const { tabId } = tab;
    const target = told(tab);
    const input = { layout, tabId, explorerSidebarPaneId, paneFocusHistory: history };
    if (kind === "select") return [{ kind, target }, layouts.focusTabInLayout(input)];
    if (kind === "takeOver") {
      const by = some();
      if (all.some((target) => nameOf(target) === nameOf(by))) return null;
      const next = layouts.replaceTabTargetInLayout({ ...input, target: by, createTabId: () => nameOf(by) });
      if (next.tabId !== tabId) renamedTab = { from: tabId, to: next.tabId };
      return [{ kind, target, by }, next.layout];
    }
    if (kind === "replace") {
      // An agent that starts from a draft takes over its tab. There are no drafts here, so this makes one.
      const by = { kind: "agent", agentId: pick(ids) };
      const already = tabs.find((tab) => nameOf(tab.target) === nameOf(by));
      // The original looks for the ID, which some agents do not have here, unlike there.
      if (already && already.tabId !== nameOf(by)) return null;
      if (already === tab) return null;
      const drafted = structuredClone(layout);
      layouts.collectAllTabs(drafted.root).find((tab) => tab.tabId === tabId).target = { kind: "draft", draftId: "draft" };
      const next = layouts.convertDraftToAgentInLayout({ ...input, layout: drafted, agentId: by.agentId });
      if (!already) renamedTab = { from: tabId, to: next.tabId };
      return [{ kind, target, by }, next.layout];
    }
    if (kind === "close") {
      const pane = layouts.findPaneContainingTab(layout.root, tabId);
      const atIndex = pane.tabIds.indexOf(tabId);
      if (!isNew(tab)) closed.set(nameOf(target), { target, paneId: pane.id, afterTabId: pane.tabIds[atIndex - 1], atIndex });
    }
    if (kind === "close") return [{ kind, target }, closeTab(layout, tab)];
    if (kind === "move") return [{ kind, target, pane: at }, layouts.moveTabToPaneInLayout({ ...input, toPaneId: paneId })];
    return [{ kind, target, pane: at, position }, layouts.splitPaneInLayout({ ...input, targetPaneId: paneId, position, createNodeId, maxTreeDepth: 5 })?.layout];
  }

  const begin = seen(layout);
  const steps = [];
  for (let left = 4 + Math.floor(random() * 24); left > 0; left--) {
    const before = layout;
    renamedTab = null;
    const result = step();
    if (!result) continue;
    const [done, next] = result;
    layout = next ?? layout;
    // As the store does it after each change.
    history = syncPaneTabFocusHistory({ previousHistory: history, previousPanes: layouts.collectAllPanes(before.root), nextPanes: layouts.collectAllPanes(layout.root), renamedTab });
    steps.push({ ...done, seen: seen(layout) });
  }
  const written = layouts.stripEphemeralTabsFromLayout(layouts.normalizeLayout(layout));
  const kept = JSON.parse(JSON.stringify(written, (name, value) => (name === "createdAt" ? 0 : value)));
  schema.parse({ layoutByWorkspace: { kept } });
  news = new Map();
  const restored = seen(layouts.restoreWorkspaceLayout(kept, explorerSidebarPaneId));
  console.log(JSON.stringify({ begin, steps, kept, restored }));
}
