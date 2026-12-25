// Lets the original app draw its panel of a worktree's setup for made-up commands, opens and closes them, and writes down
// what it shows after each step. The Rust client has to show the same: see paseo-workspaces/tests/worktree_setup.rs.
//
//   node record-worktree-setup.mjs <Paseo's source, at the version of the port> <file> [--stories 40] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals: [source, file], values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "40" }, seed: { type: "string", default: "1" } },
});

/** The parts of a screen, as plain objects. A state is told by its place, which is enough for this one panel. */
const jsx = `
  export const Fragment = ({ children }) => children;
  export const jsx = (type, props) => (typeof type === "function" ? type(props) : { type, ...props });
  export const jsxs = jsx;
`;
const icon = (name) => `export default "${name}";`;
const app = await buildApp(source, `
  export { setupPanelRegistration as panel } from "@/panels/setup-panel";
  export { en } from "@/i18n/resources/en";
`, {
  react: `
    export const useCallback = (use) => use;
    export const useMemo = (make) => make();
    export const useEffect = () => {};
    export const useState = (first) => {
      const at = globalThis.states.next++;
      const { kept } = globalThis.states;
      if (!(at in kept)) kept[at] = first;
      return [kept[at], (change) => { kept[at] = typeof change === "function" ? change(kept[at]) : change; }];
    };
  `,
  "react/jsx-runtime": jsx,
  "react-native": `export const [Pressable, ScrollView, Text, View] = ["button", "scroll", "text", "view"];`,
  "react-native-unistyles": `
    export const StyleSheet = { create: () => ({}) };
    export const withUnistyles = (what) => what;
  `,
  "react-i18next": "export const useTranslation = () => ({ t: globalThis.t });",
  "tiny-invariant": "export default () => {};",
  "lucide-react-native/icons/circle-check": icon("completed"),
  "lucide-react-native/icons/circle-alert": icon("failed"),
  "lucide-react-native/icons/chevron-right": icon("arrow"),
  "lucide-react-native/icons/square-terminal": icon("terminal"),
  "@/components/ui/loading-spinner": `export const LoadingSpinner = "running";`,
  "@/components/ui/alert": `export const Alert = "alert";`,
  "@/components/ui/button": `export const Button = "action";`,
  "@/panels/pane-context": `
    const workspace = { serverId: "s", workspaceId: "w", key: "s:w" };
    export const usePaneContext = () => ({ workspace, target: { kind: "setup", workspaceId: "w" } });
  `,
  "@/panels/panel-registry": "export const definePanel = (_, panel) => panel;",
  "@/stores/workspace-setup-store": `
    export const useWorkspaceSetupStore = (select) => select({ snapshots: { "s:w": globalThis.said } });
  `,
  "@/stores/session-store-hooks": `
    export const useWorkspaceFields = (_, __, select) => select({ setupStatus: globalThis.said?.status });
  `,
  "@/runtime/host-runtime": "export const useHostRuntimeClient = () => null;",
  "@/runtime/host-features": "export const useHostFeature = () => true;",
  "@/components/retained-panel": "export const useRetainedPanelActive = () => true;",
  "@/hooks/use-app-visible": "export const useAppActivelyVisible = () => true;",
  "@/styles/code-surface": "export const CODE_SURFACE_DATASET = {};",
}, ["setup-panel.tsx"]);

globalThis.t = (key, all = {}) => {
  const text = key.split(".").reduce((found, part) => found[part], app.en);
  return text.replace(/{{(\w+)}}/g, (_, name) => all[name]);
};

const children = ({ children }) => [children].flat(9).filter((child) => child && typeof child === "object");
const all = (tree) => [tree, ...children(tree).flatMap(all)];
const text = (tree) => [tree.children].flat(9).filter((child) => typeof child === "string").join("");

function draw() {
  globalThis.states.next = 0;
  const tree = app.panel.component({});
  const parts = all(tree);
  const status = text(parts.find((part) => part.testID === "workspace-setup-status"));
  const { tooltip, icon } = app.panel.useDescriptor({ kind: "setup", workspaceId: "w" }, { serverId: "s", workspaceId: "w" });
  const buttons = parts.filter((part) => part.type === "button");
  const alerts = parts.filter((part) => part.type === "alert").map(({ title, description }) => [title, description]);
  const rows = parts.filter((part) => children(part)[0]?.type === "button").map((row) => {
    const [button, details] = children(row);
    const inside = all(button);
    const [command, duration] = inside.filter((part) => part.type === "text").map(text);
    const [log, ...problems] = details ? all(details).filter((part) => part.type === "text").map(text) : [];
    const state = inside.find((part) => ["running", "completed", "failed"].includes(part.type)).type;
    return { command, duration: duration ?? null, state, log: log ?? null, problem: problems[0] ?? null };
  });
  const inRows = new Set(parts.filter((part) => children(part)[0]?.type === "button").flatMap(all));
  const others = parts.filter((part) => part.type === "text" && !inRows.has(part) && !part.testID).map(text);
  return { buttons, shown: { status, tab: [tooltip, icon], alerts, rows, others } };
}

function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const output = () => pick(["", " \n", "\ufeff", "\u0085", "done\n", "10%\r50%\r100%\nready", "windows\r\nlines\r\n", "a\n\n  b"]);
  const time = () => pick([undefined, 0, 12.5, 999, 1000, 59_999, 60_000, 754_321, 4_000_000]);
  const command = (index) => ({
    index, command: pick(["npm ci", "cargo build", ""]), cwd: "/w", status: pick(["running", "completed", "completed", "failed"]),
    log: output(), exitCode: null, durationMs: time(),
  });
  const said = () => {
    if (random() < 0.1) return null;
    const commands = Array.from({ length: Math.floor(random() * 5) }, (_, index) => command(index + 1));
    const status = pick(["running", "running", "completed", "failed", "blocked"]);
    const blockedSource = status === "blocked" && random() < 0.7 ? { kind: "change_request", forge: "github", number: 3, headRepository: "ann/app" } : undefined;
    return { status, detail: { type: "worktree_setup", worktreePath: "/w", branchName: "b", log: "", commands }, error: pick([null, null, "", "It broke"]), blockedSource };
  };
  globalThis.states = { kept: [], next: 0 };
  const steps = [];
  for (let count = 0; count < 12; count += 1) {
    const { buttons } = globalThis.said === undefined || count === 0 ? { buttons: [] } : draw();
    const pressed = buttons.length > 0 && random() < 0.75 ? Math.floor(random() * buttons.length) : null;
    if (pressed === null) globalThis.said = said();
    else buttons[pressed].onPress();
    steps.push({ ...(pressed === null ? { said: globalThis.said } : { pressed }), shown: draw().shown });
  }
  return { seed, steps };
}

const first = Number(values.seed);
const stories = Array.from({ length: Number(values.stories) }, (_, index) => story(first + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories`);
