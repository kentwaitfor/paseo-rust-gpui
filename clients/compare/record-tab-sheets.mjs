// Writes down where the original app has the tabs of a workspace, and which of them are in sheets over a narrow
// window, in random stories for the tests of paseo-workspaces. That code is in no package, so this needs a clone
// of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-tab-sheets.mjs <clone> [--stories 80] [--seed 1] > ../paseo-workspaces/tests/original-tab-sheets.jsonl

import { registerHooks } from "node:module";
import { parseArgs } from "node:util";

import { appOf } from "./app-source.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});
const host = "host";
const workspace = "here";
const workspaceKey = `${host}:${workspace}`;

/** What the store asks other parts of the app for. The story sets it. */
const world = (globalThis.world = { agents: new Map(), unsaved: new Set() });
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
  "@/shell-layout/layout-mode": `export const resolveInitialWorkspaceLayoutMode = () => "compact";`,
  "@/plugins/workspace-panels/locations": "export const panelTargetSupportsHostForWorkspaceKey = () => true;",
  "@/panels/panel-instance-attributes":
    "export const getWorkspacePanelAttributes = (_, tabId) => ({ modified: globalThis.world.unsaved.has(tabId) });",
  "@/stores/session-store": `export const useSessionStore = { getState: () => ({
    sessions: { ${host}: { agents: globalThis.world.agents, agentDetails: new Map() } },
  }) };`,
};
registerHooks({ resolve: (name, context, next) => (name in parts ? module(parts[name]) : next(name, context)) });
const { createWorkspaceLayoutStore, selectSheetTab, selectPaneFocusSuspended } = await load("stores/workspace-layout-store.ts");
const layouts = await load("stores/workspace-layout-actions.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const agent = (id) => ({ kind: "agent", agentId: id });
const targets = [
  ...["root", "other", "child", "second", "far", "unknown"].map(agent),
  ...["x", "y"].map((id) => ({ kind: "terminal", terminalId: id })),
  ...["a", "b", "c", "d"].map((id) => ({ kind: "file", path: `src/${id}.rs` })),
  ...["p", "q"].map((id) => ({ kind: "provider_subagent", parentAgentId: "root", subagentId: id })),
];
const nameOf = (target) => `${target.kind}_${target.agentId ?? target.terminalId ?? target.path ?? target.subagentId ?? ""}`;
const panesOf = (layout) => layouts.collectAllPanes(layout.root).filter((pane) => pane.id !== layouts.EXPLORER_SIDEBAR_PANE_ID);

for (let count = Number(values.stories); count > 0; count--) {
  const store = createWorkspaceLayoutStore();
  world.unsaved.clear();
  world.agents = new Map(
    Object.entries({ root: null, other: null, child: "root", second: "child", far: "root" }).map(([id, parent]) => {
      const labels = parent ? { "paseo.parent-agent-id": parent } : {};
      return [id, { serverId: host, workspaceId: id === "far" ? "there" : workspace, parentAgentId: parent, labels }];
    }),
  );
  const own = () => store.getState();
  const layout = () => own().layoutByWorkspace[workspaceKey];
  const sheets = () => own().sheetsByWorkspace[workspaceKey] ?? [];
  const tabs = () => panesOf(layout()).flatMap((pane) => pane.tabs);
  own().openTab({ workspaceKey, target: { kind: "terminal", terminalId: "x" }, intent: "reveal" });

  const seen = () => {
    const all = [...tabs(), ...sheets().map((sheet) => sheet.tab)];
    const name = (id) => nameOf(all.find((tab) => tab.tabId === id).target);
    const isThere = (id) => all.some((tab) => tab.tabId === id);
    const parents = Object.entries(layout().parentTabIdByTabId ?? {});
    return {
      panes: panesOf(layout()).map((pane) => ({ tabs: pane.tabs.map((tab) => nameOf(tab.target)), selected: name(pane.focusedTabId) })),
      focused: panesOf(layout()).findIndex((pane) => pane.id === layout().focusedPaneId),
      parents: Object.fromEntries(parents.map(([child, parent]) => [name(child), name(parent)])),
      sheets: sheets().map(({ tab, policy, parentTabId }) => ({
        tab: nameOf(tab.target),
        mayBeTab: policy.openAsTab,
        parent: isThere(parentTabId) ? name(parentTabId) : null,
      })),
      isCovered: selectPaneFocusSuspended(own(), workspaceKey),
    };
  };

  /** What the user did, after it is done. */
  function step() {
    const kind = pick(["reveal", "reveal", "reveal", "reveal", "reveal", "background", "select", "close", "closeSheet", "front", "promote", "hold", "hold", "widen", "split", "follow"]);
    const target = pick(targets);
    // The user came from what is to see, or from another tab.
    const parent = random() < 0.7 ? (sheets().at(-1)?.tab ?? pick(tabs())) : undefined;
    const from = { parent: parent?.target, parentTabId: parent?.tabId };
    const open = { workspaceKey, target, parentTabId: from.parentTabId };
    switch (kind) {
      case "reveal":
        own().openTab({ ...open, intent: "reveal", pin: true });
        return { kind, target, parent: from.parent };
      case "background":
        // Here, a subject is never both in a tab and in a sheet.
        if (sheets().some((sheet) => nameOf(sheet.tab.target) === nameOf(target))) return null;
        own().openTab({ workspaceKey, target, intent: "background", placement: { mode: "prefer", paneId: layouts.DEFAULT_PANE_ID } });
        return { kind, target };
      case "select": {
        const tab = pick(tabs());
        own().focusTab(workspaceKey, tab.tabId);
        return { kind, target: tab.target };
      }
      case "close": {
        const tab = pick(tabs());
        if (tabs().length === 1) return null;
        own().closeTabs(workspaceKey, [{ tabId: tab.tabId }]);
        return { kind, target: tab.target };
      }
      case "closeSheet": {
        const sheet = pick(sheets());
        if (!sheet) return null;
        own().closeTab(workspaceKey, sheet.tab.tabId);
        return { kind, target: sheet.tab.target };
      }
      case "front": {
        const sheet = pick(sheets());
        if (!sheet) return null;
        own().openTabInFront(workspaceKey, sheet);
        return { kind, target: sheet.tab.target };
      }
      case "promote": {
        // From the list of subagents, which shows the sheet itself.
        const sheet = selectSheetTab(own(), { ...open, preferredTabId: `page_${nameOf(target)}` });
        const isOpen = sheets().some((sheet) => nameOf(sheet.tab.target) === nameOf(target));
        if (isOpen) return null;
        if (sheet) own().openTabInFront(workspaceKey, sheet);
        return { kind, target, parent: from.parent, isSheet: sheet !== null };
      }
      case "hold": {
        const sheet = pick(sheets());
        if (!sheet) return null;
        const { tabId } = sheet.tab;
        const isUnsaved = !world.unsaved.delete(tabId);
        if (isUnsaved) world.unsaved.add(tabId);
        return { kind, target: sheet.tab.target, isUnsaved };
      }
      case "widen":
        own().setLayoutMode("split-panes");
        own().setLayoutMode("compact");
        return { kind };
      case "split": {
        if (panesOf(layout()).length > 2) return null;
        const at = Math.floor(random() * panesOf(layout()).length);
        const tab = pick(tabs());
        if (tabs().length === 1) return null;
        own().splitPane(workspaceKey, { tabId: tab.tabId, targetPaneId: panesOf(layout())[at].id, position: "right" });
        return { kind, target: tab.target, pane: at };
      }
      case "follow": {
        const child = world.agents.get("child");
        const [isGone, isAlone] = [random() < 0.4, random() < 0.3];
        Object.assign(child, isAlone ? { parentAgentId: null, labels: {} } : { parentAgentId: "root", labels: { "paseo.parent-agent-id": "root" } });
        const active = [...(isGone ? [] : ["child"]), "other", "root", "second"];
        const terminals = ["x", "y"];
        own().reconcileTabs(workspaceKey, {
          agentsHydrated: true,
          terminalsHydrated: false,
          activeAgentIds: active,
          foreignAgentIds: ["far"],
          autoOpenAgentIds: active.filter((id) => !world.agents.get(id).parentAgentId),
          knownTerminalIds: terminals,
          standaloneTerminalIds: [],
        });
        return { kind, isGone, isAlone };
      }
    }
  }

  const names = new Map();
  /** A tab that closed and is there again counts as another one there, but not here. */
  const isBack = () => {
    const all = [...tabs(), ...sheets().map((sheet) => sheet.tab)];
    for (const tab of all) names.set(tab.tabId, nameOf(tab.target));
    const isOpen = (id) => all.some((tab) => tab.tabId === id);
    const isNamed = (name) => all.some((tab) => nameOf(tab.target) === name);
    return sheets().some(({ parentTabId: id }) => id && !isOpen(id) && isNamed(names.get(id)));
  };
  const steps = [];
  for (let left = 6 + Math.floor(random() * 24); left > 0; left--) {
    const done = step();
    // With what shows it, this is gone.
    for (const id of world.unsaved) if (!sheets().some((sheet) => sheet.tab.tabId === id)) world.unsaved.delete(id);
    // New tabs all have the same name.
    if (isBack() || tabs().filter((tab) => tab.target.kind === "new_tab").length > 1) break;
    if (done) steps.push({ ...done, seen: seen() });
  }
  console.log(JSON.stringify({ steps }));
}
