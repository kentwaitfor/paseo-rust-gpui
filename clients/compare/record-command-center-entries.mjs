// Asks the original app which actions and choices its command center has in random situations, and writes them down in
// order. The Rust client has to have the same: see paseo-command-center-entries/tests/entries.rs.
//
//   node record-command-center-entries.mjs <Paseo's source, at the version of the port> <file> [--stories 150] [--seed 1]

import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "150" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = path.resolve(source, "packages/app/src");

const PARTS = {
  root: "command-center/root-registration.tsx", workspace: "command-center/workspace-registration.tsx",
  agent: "command-center/agent-control-registration.tsx", rewind: "components/rewind/command-center-registration.tsx",
};
/** Only their names count, because the drawings are the same. */
const texts = [...Object.values(PARTS), "command-center/theme-icon.tsx", "agent-controls/icons.ts"].map((name) => readFileSync(path.join(app, name), "utf8"));
const icons = texts.flatMap((text) => [...text.matchAll(/"(lucide-react-native\/icons\/([a-z0-9-]+))"/g)]);
const iconParts = Object.fromEntries(icons.map(([, name, icon]) => [name, `export default ${JSON.stringify(icon)};`]));

/** What the hooks get, and what was done. */
const now = (globalThis.now = { texts: {}, registry: null, does: [], labels: [] });
const did = `const did = (...what) => { globalThis.now.does.push(what); };`;
const translate = `
  const t = (key, all = {}) => {
    const text = key.split(".").reduce((found, part) => found?.[part], globalThis.now.texts) ?? key;
    return text.replace(/{{(\\w+)}}/g, (_, name) => all[name]);
  };`;
const store = (state) => `const state = () => (${state}); const use = (select) => select(state()); use.getState = state;`;

const built = await buildApp(source, `
  export { CommandCenterRootActions } from "@/${PARTS.root.replace(".tsx", "")}";
  export { useWorkspaceCommandCenterActions } from "@/${PARTS.workspace.replace(".tsx", "")}";
  export { useAgentControlCommandCenterActions } from "@/${PARTS.agent.replace(".tsx", "")}";
  export { RewindCommandCenterRegistration } from "@/${PARTS.rewind.replace(".tsx", "")}";
  export { createCommandCenterRegistry } from "@/command-center/registry";
  export { en } from "@/i18n/resources/en";
`, {
  ...iconParts,
  react: partly(`
    useState: (first) => [first, () => {}], useMemo: (make) => make(), useCallback: (act) => act, useRef: (current) => ({ current }),
    useEffect: (act) => { act(); }, useSyncExternalStore: (_, get) => get(), createContext: () => ({}), useContext: () => globalThis.now.registry,
    memo: (part) => part, forwardRef: (part) => part, lazy: (part) => part, createElement: () => ({}),`),
  "react/jsx-runtime": "export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;",
  "react-native": partly(`View: "view"`),
  "react-native-unistyles": partly("withUnistyles: (part) => part, StyleSheet: { create: () => ({}) }"),
  "react-i18next": partly(`useTranslation: () => ({ t, i18n: { language: "en" } })`, translate),
  i18next: partly("createInstance: () => i18n", `${translate} const i18n = { t, use: () => i18n, init: async () => {}, on() {}, language: "en" };`),
  "@tanstack/react-query": partly("useMutation: () => ({ mutateAsync: async ({ mode }) => did('rewinds', mode), isPending: false }), useIsMutating: () => 0, useQueryClient: () => ({ isMutating: () => 0 })", did),
  "expo-router": partly("router: { navigate: (to) => did('goes', to), push: (to) => did('goes', to) }", did),
  "@/actions": partly("useActionRegistry: () => ({ dispatch: (id) => did('runs', id), canDispatch: () => true })", did),
  "@/keyboard": partly("useKeybindings: () => [], getDisplayPlatform: () => 'other', displayKeysFor: (_, id) => id, useHardwareKeyboardPresent: () => globalThis.now.hasKeyboard"),
  "@/contexts/toast-context": partly("useToast: () => ({ show: () => () => {}, error() {}, copied() {} })"),
  "@/desktop/host": partly("getDesktopHost: () => null"),
  "@/hooks/use-open-add-project": partly("useOpenAddProject: () => () => did('runs', 'paseo/project.open')", did),
  "@/hooks/use-import-session": partly("useImportSession: () => ({ open: () => did('imports'), sheet: null })", did),
  "@/hooks/use-workspace-clipboard-actions": partly("useWorkspaceClipboardActions: () => ({ copyPath: () => did('copies', 'path'), copyBranchName: () => did('copies', 'branch') })", did),
  "@/utils/command-center-focus-restore": partly("clearCommandCenterFocusRestoreElement() {}"),
  "@/utils/host-routes": "export const buildSettingsRoute = () => 'settings', buildNewWorkspaceRoute = () => 'home', buildSchedulesRoute = () => 'schedules';",
  "@/workspace-switcher": partly("openWorkspaceSwitcherSticky: () => did('runs', 'paseo/workspace.switcher.next')", did),
  "@/stores/keyboard-shortcuts-store": partly("useKeyboardShortcutsStore: use", `${did} ${store("{ commandCenterOpen: true, setShortcutsDialogOpen: () => did('runs', 'paseo/shortcuts-dialog.toggle') }")}`),
  "@/stores/sidebar-view-store": partly("useSidebarViewStore: use", `${did} ${store("{ groupMode: globalThis.now.grouping, setGroupMode: (mode) => did('groups', mode) }")}`),
  "@/stores/panel-store": partly("usePanelStore: use", `${did} ${store("{ toggleMobileAgentList: () => did('runs', 'paseo/sidebar.toggle.left'), toggleDesktopAgentList: () => did('runs', 'paseo/sidebar.toggle.left') }")}`),
  "@/stores/navigation-active-workspace-store": partly("useActiveWorkspaceSelection: () => globalThis.now.workspace && { serverId: 'h', workspaceId: 'w' }"),
  "@/stores/workspace-layout-store": `
    export const useWorkspaceLayoutStore = (select) => select({ layoutByWorkspace: new Proxy({}, { get: () => globalThis.now.layout }) });
    export const findPaneById = (root) => root.pane; export const collectAllTabs = (root) => root.tabs;`,
  "@/stores/session-store-hooks": partly("useWorkspaceDirectory: () => globalThis.now.workspace && '/work', useWorkspaceFields: (h, w, select) => globalThis.now.workspace && select(globalThis.now.workspace)"),
  "@/stores/workspace-setup-store": partly("shouldShowWorkspaceSetup: () => globalThis.now.hasSetup"),
  "@/stores/session-store": partly("useSessionStore: use, selectAgentTimelineState: () => globalThis.now.timeline",
    store("{ sessions: { h: { client: {}, messageSubmissions: new Map(), agentStreamHead: new Map() } } }")),
  "@/composer/submission/model": partly("hasActiveMessageSubmission: () => false"),
  "@/runtime/host-features": partly("useHostFeature: () => globalThis.now.canPin"),
  "@/constants/layout": partly("useIsCompactFormFactor: () => false, supportsDesktopPaneSplits: () => globalThis.now.canSplit"),
  "@/constants/platform": partly("getIsElectron: () => globalThis.now.hasBrowser, isNative: false, isWeb: true"),
  "@/git/use-actions": partly("useGitActions: () => globalThis.now.git, useGitActionRunner: () => (action) => did('git', action.id)", did),
  "@/git/action-icons": "export const GIT_ACTION_ICONS = { archive: { type: 'archive', props: {} } };",
  "@/workspace-labels": `
    export { buildWorkspaceLabelPickerRows } from "@/workspace-labels/internal/picker-model";
    ${did}
    export const workspaceLabelErrorMessage = () => "";
    export const workspaceLabels = { setAssignment: async ({ label, assigned }) => did("labels", label.name, assigned) };
    export const useWorkspaceLabelProjection = () => {
      const labels = globalThis.now.labels.map(([name, color]) => ({ name, color }));
      return { labels, targetHost: labels.length ? { status: "online" } : null };
    };`,
  "@/workspace-labels/swatch": "export const WorkspaceLabelDot = 'label';",
  "@/appearance/theme-options": `
    import { resolveThemeCatalog } from "@/appearance/theme-catalog";
    ${translate} ${did}
    export const useThemeOptions = () => resolveThemeCatalog({
      theme: globalThis.now.theme, pluginThemes: [], selectedPluginTheme: null,
      labelForBuiltIn: (name) => t("settings.appearance.theme.options." + name), onSelectBuiltIn: (name) => did("theme", name),
    });`,
  "@/components/provider-icons": "export const useProviderIcons = () => (id) => 'provider ' + id;",
  "@/agent-profiles": partly(""),
  "@/plugins/icons": "export const isLucideIconName = () => false, pluginIconComponent = () => null;",
}, [...Object.values(PARTS).map((name) => path.basename(name)), "provider.tsx", "icon.tsx", "theme-icon.tsx", "command-center-icon.tsx"]);
now.texts = built.en;

const GIT = [
  "commit", "pull", "push", "pull-and-push", "pr", "merge-pr-squash", "merge-pr-merge", "merge-pr-rebase", "enable-pr-auto-merge-squash",
  "enable-pr-auto-merge-merge", "enable-pr-auto-merge-rebase", "disable-pr-auto-merge", "merge-branch", "merge-from-base", "archive-workspace",
];
const THEMES = ["auto", "light", "dark", "zinc", "midnight", "claude", "ghostty", "nikus", "pureBlack", "plugin"];
const MODES = [
  { id: "build", label: "Build" }, { id: "acceptEdits", label: "Accept Edits", icon: "ShieldAlert" }, { id: "plan", label: "Plan Mode" },
  { id: "https://example.com/modes#plan", label: "Plan" }, { id: "think", label: "Think", colorTier: "planning" }, { id: "own", label: "" },
];

/** The name of a drawing, and how thick its lines are, or the color of a dot. */
function drawn(icon) {
  const { type, props } = icon({ size: 16 });
  if (type === "label") return [type, props.color];
  if (type === "view") return ["swatch", props.style[1].backgroundColor.toLowerCase()];
  // Those of Git are already drawn.
  return [type, props.strokeWidth ?? 2];
}

async function plain(entry) {
  const { id, group, keywords, visibility, presentation, sublist } = entry;
  now.does = [];
  await entry.run?.();
  const { kind, path: names, title, subtitle, sectionTitle, value, selected, shortcutKeys, icon } = presentation;
  return {
    id: id.replace("rewind:h:a:", "rewind:"), group, keywords, visibility, icon: drawn(icon), does: now.does,
    ...(kind === "choice" ? { path: names, selected } : { title, subtitle, sectionTitle, value, shortcut: shortcutKeys }),
    ...(sublist && { sublist: {
      id: sublist.id, title: sublist.title, placeholder: sublist.placeholder, items: await all(sublist.items ?? []),
    } }),
  };
}

const all = async (entries) => {
  const made = [];
  for (const entry of entries) made.push(await plain(entry));
  return made;
};

async function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (chance = 0.5) => random() < chance;
  const some = (list, chance = 0.5) => list.filter(() => maybe(chance));

  const root = { theme: pick(THEMES), grouping: pick(["project", "status", "none"]), hasKeyboard: maybe(0.8) };
  const isGit = maybe(0.8);
  const offers = isGit ? some(GIT, 0.4) : [];
  const count = pick([0, 1, 2, 3]);
  const workspace = maybe(0.8) ? {
    // The first one can be among the others.
    git: isGit ? { first: maybe(0.8) ? pick(GIT) : null, others: offers } : null,
    canArchive: maybe(), branch: isGit && maybe(0.8) ? pick(["main", "fix/pin"]) : null, isPinned: maybe(0.8) ? maybe() : null, hasSetup: maybe(),
    tabs: count, open: count && maybe(0.9) ? { kind: pick(["agent", "terminal", "file", "files"]), place: Math.floor(random() * count) } : null,
    canSplit: maybe(), hasBrowser: maybe(),
  } : null;
  const models = (provider) => some(["fast", "slow", "older", ""], 0.7).map((model) => [model, `${provider} ${model || "Default"}`]);
  const providers = some(["claude", "codex", "opencode", "own"], 0.6).map((id) => ({ id, label: id.toUpperCase(), models: maybe(0.8) ? models(id) : null }));
  const levels = some(["low", "medium", "high", "xhigh"]).map((id) => [id, `${id} effort`]);
  const modes = some(MODES, 0.6);
  const agent = maybe(0.8) ? {
    provider: pick(["claude", "codex", "own"]), model: pick(["fast", "slow", "gone"]), providers, levels, level: pick(["low", "high", "gone"]),
    modes, mode: pick(["build", "plan", "gone"]), usualMode: pick([null, "acceptEdits", "plan"]),
    options: some([
      { type: "toggle", key: "plan_mode", label: "Plan", icon: "list-todo" }, { type: "toggle", key: "fast_mode", label: "Fast", icon: pick(["zap", undefined]) },
      { type: "toggle", key: "auto_accept", label: "Auto" },
    ], 0.4).map((control) => ({ ...control, isOn: maybe() })),
  } : null;
  if (workspace) {
    workspace.labels = some([["Blocked", "red"], ["later", "violet"], ["Needs review", "sky"]], 0.3).map((label) => [...label, maybe()]);
  }
  const rewind = agent && Object.fromEntries(["supportsRewindConversation", "supportsRewindFiles", "supportsRewindBoth"].map((name) => [name, maybe()]));

  now.registry = built.createCommandCenterRegistry();
  Object.assign(now, root);
  built.CommandCenterRootActions();
  now.workspace = null;
  if (workspace) {
    const git = (id) => ({ id, label: `Label of ${id}`, icon: { type: id, props: {} } });
    const tabs = Array.from({ length: count }, (_, index) => ({ tabId: `${index}`, target: { kind: workspace.open?.place === index ? workspace.open.kind : "draft" } }));
    Object.assign(now, workspace, {
      workspace: { id: "w", pinnedAt: workspace.isPinned ? "2026-01-01T00:00:00.000Z" : null, gitRuntime: { currentBranch: workspace.branch },
        labels: workspace.labels.filter(([,, isAssigned]) => isAssigned).map(([name]) => name.toUpperCase()) },
      canPin: workspace.isPinned !== null,
      git: {
        isGit, archiveWorkspace: !isGit && workspace.canArchive ? () => now.does.push(["archives"]) : null,
        gitActions: { primary: workspace.git?.first ? git(workspace.git.first) : null, secondary: offers.map(git), menu: [] },
      },
      layout: { root: { tabs, pane: { tabIds: tabs.map(({ tabId }) => tabId), focusedTabId: workspace.open && `${workspace.open.place}` } } },
    });
  }
  built.useWorkspaceCommandCenterActions();
  if (agent) {
    const chooses = (what) => (...id) => { now.does.push([what, ...id]); };
    built.useAgentControlCommandCenterActions({ sourceId: "agent", enabled: true, controls: {
      serverId: "h", ownerKey: "a", provider: agent.provider, profiles: null,
      providerDefinitions: [{ id: agent.provider, defaultModeId: agent.usualMode, modes: agent.modes.map((mode) => ({ icon: "ShieldCheck", ...mode })) }],
      models: {
        providers: providers.map(({ id, label, models: own }) => ({
          id, label, modelSelection: own ? { kind: "models", rows: own.map(([modelId, modelLabel]) => ({ provider: id, providerLabel: label, modelId, modelLabel })) } : { kind: "loading" },
        })),
        selectedProvider: agent.provider, selectedModelId: agent.model, select: chooses("model"),
      },
      thinking: { options: levels.map(([id, label]) => ({ id, label })), selectedId: agent.level, select: chooses("thinking") },
      modes: { options: agent.modes, selectedId: agent.mode, select: chooses("mode") },
      optionControls: {
        controls: agent.options, options: Object.fromEntries(agent.options.map(({ key, isOn }) => [key, isOn])), onSetOption: chooses("option"),
      },
    } });
    now.timeline = { status: "synced", items: [{ kind: "user_message", messageId: "m", text: "Hello" }] };
    built.RewindCommandCenterRegistration({ serverId: "h", agentId: "a", capabilities: rewind, timelineSync: { status: "idle" }, enabled: true });
  }
  return { root, workspace, agent, rewind, entries: await all(now.registry.getSnapshot().contributions) };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) stories.push(await story(Number(values.seed) * 100_000 + index));
// Most entries are in many stories, so the first line has each of them once, and the stories have their places in it.
const known = new Map();
const place = (entry) => {
  const text = JSON.stringify(entry);
  if (!known.has(text)) known.set(text, known.size);
  return known.get(text);
};
const lines = stories.map((one) => JSON.stringify({ ...one, entries: one.entries.map(place) }));
writeFileSync(file, `[${[...known.keys()].join(",")}]\n${lines.join("\n")}\n`);
console.log(`${stories.length} stories with ${known.size} different entries`);
