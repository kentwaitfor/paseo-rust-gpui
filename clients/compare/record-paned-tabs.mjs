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
const tabId = (target) => `${target.kind}_${target.agentId ?? target.terminalId ?? target.path}`;

const panesOf = (layout) => layouts.collectAllPanes(layout.root).filter((pane) => pane.id !== explorerSidebarPaneId);
const isNew = (tab) => tab.target.kind === "new_tab";
const own = (pane) => pane.tabs.filter((tab) => !isNew(tab));

/** What each pane has, in the order in which they are read. The tab for a new one counts as nothing. */
const seen = (layout) => ({
  panes: panesOf(layout).map((pane) => ({
    tabs: own(pane).map((tab) => tab.tabId),
    selected: own(pane).find((tab) => tab.tabId === pane.focusedTabId)?.tabId ?? null,
  })),
  focused: panesOf(layout).findIndex((pane) => pane.id === layout.focusedPaneId),
});

for (let count = Number(values.stories); count > 0; count--) {
  let layout = layouts.createWorkspaceLayoutWithExplorerSidebar();
  let history;
  let nodes = 0;
  let renamedTab = null;
  /** Where each tab was when it closed last, as `captureTabSnapshot` keeps it. */
  const closed = new Map();
  const createNodeId = (prefix) => `${prefix}_${++nodes}`;
  const open = (layout, name, target, placement = layouts.FOCUSED_PANE_PLACEMENT, insertionPosition) =>
    layouts[name]({ layout, target, now: 0, placement, insertionPosition, explorerSidebarPaneId, paneFocusHistory: history })?.layout ?? layout;
  const closePane = (layout, paneId) => layouts.closePaneInLayout({ layout, paneId, explorerSidebarPaneId });

  /** What the user did, and the layout after it if that changed anything. */
  function step() {
    const panes = panesOf(layout);
    const at = Math.floor(random() * panes.length);
    const paneId = panes[at].id;
    const all = panes.flatMap(own).map((tab) => tab.target);
    const kind = pick(["go", "goIn", "terminals", "select", "close", "close", "reopen", "replace", "split", "splitWith", "splitWith", "move", "move", "order", "focus", "closePane"]);
    const position = pick(["left", "right", "top", "bottom"]);
    switch (kind) {
      case "go": {
        const target = some();
        return [{ kind, target }, open(layout, "revealTargetInLayout", target)];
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
        const told = { kind, target };
        if (!layouts.findPaneById(layout.root, paneId)) return [told, open(layout, "revealTargetInLayout", target)];
        return [told, open(layout, "revealTargetInLayout", target, { mode: "pane", paneId }, { afterTabId, atIndex })];
      }
      case "split":
        return [{ kind, pane: at, position }, layouts.splitPaneEmptyInLayout({ layout, targetPaneId: paneId, position, createNodeId, maxTreeDepth: 5 })?.layout];
      case "focus":
        return [{ kind, pane: at }, layouts.focusPaneInLayout({ layout, paneId })];
      case "closePane":
        return [{ kind, pane: at }, closePane(layout, paneId)];
      case "order": {
        const tabs = own(panes[at]).map((tab) => tab.target).sort(() => random() - 0.5);
        return [{ kind, pane: at, targets: tabs }, layouts.reorderPaneTabsInLayout({ layout, paneId, tabIds: tabs.map(tabId) })];
      }
    }
    const target = pick(all);
    if (!target) return null;
    const input = { layout, tabId: tabId(target), explorerSidebarPaneId, paneFocusHistory: history };
    if (kind === "select") return [{ kind, target }, layouts.focusTabInLayout(input)];
    if (kind === "replace") {
      // An agent that starts from a draft takes over its tab. There are no drafts here, so this makes one.
      const by = { kind: "agent", agentId: pick(ids) };
      if (tabId(by) === tabId(target)) return null;
      const drafted = structuredClone(layout);
      layouts.collectAllTabs(drafted.root).find((tab) => tab.tabId === tabId(target)).target = { kind: "draft", draftId: "draft" };
      const next = layouts.convertDraftToAgentInLayout({ ...input, layout: drafted, agentId: by.agentId });
      if (!all.some((tab) => tabId(tab) === tabId(by))) renamedTab = { from: tabId(target), to: next.tabId };
      return [{ kind, target, by }, next.layout];
    }
    if (kind === "close") {
      const pane = layouts.findPaneContainingTab(layout.root, tabId(target));
      const atIndex = pane.tabIds.indexOf(tabId(target));
      closed.set(tabId(target), { target, paneId: pane.id, afterTabId: pane.tabIds[atIndex - 1], atIndex });
    }
    if (kind === "close") return [{ kind, target }, layouts.closeTabInLayout(input)];
    if (kind === "move") return [{ kind, target, pane: at }, layouts.moveTabToPaneInLayout({ ...input, toPaneId: paneId })];
    return [{ kind, target, pane: at, position }, layouts.splitPaneInLayout({ ...input, targetPaneId: paneId, position, createNodeId, maxTreeDepth: 5 })?.layout];
  }

  const steps = [];
  for (let left = 4 + Math.floor(random() * 24); left > 0; left--) {
    const before = layout;
    renamedTab = null;
    const result = step();
    if (!result) continue;
    const [told, next] = result;
    layout = next ?? layout;
    // As the store does it after each change.
    history = syncPaneTabFocusHistory({ previousHistory: history, previousPanes: layouts.collectAllPanes(before.root), nextPanes: layouts.collectAllPanes(layout.root), renamedTab });
    steps.push({ ...told, seen: seen(layout) });
  }
  const written = layouts.stripEphemeralTabsFromLayout(layouts.normalizeLayout(layout));
  const kept = JSON.parse(JSON.stringify(written, (name, value) => (name === "createdAt" ? 0 : value)));
  schema.parse({ layoutByWorkspace: { kept } });
  const restored = seen(layouts.restoreWorkspaceLayout(kept, explorerSidebarPaneId));
  console.log(JSON.stringify({ steps, kept, restored }));
}
