// Writes down what the original app makes of the panes of a workspace in random stories, for the tests of
// paseo-workspaces. That code is in no package, so this needs a clone of https://github.com/getpaseo/paseo
// at the tag v0.22.4.
//
//   node record-panes.mjs <clone> [--stories 60] [--seed 1] > ../paseo-workspaces/tests/original-panes.jsonl

import { createRequire, registerHooks } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parityURL = new URL("../../parity/package.json", import.meta.url).href;
const parity = createRequire(parityURL);
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
const zod = pathToFileURL(protocol.resolve("zod")).href;
const invariant = "data:text/javascript,export default (truth, text) => { if (!truth) throw new Error(text); }";
// Names the empty tab of a new pane. The real one comes with the whole chat.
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
const load = (file) => import(pathToFileURL(path.join(app, file)).href);
const layouts = await load("stores/workspace-layout-actions.ts");
const { findAdjacentPane } = await load("utils/split-navigation.ts");
const { computeResizeHandleSizes } = await load("components/resize-handle-sizes.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const explorerSidebarPaneId = layouts.EXPLORER_SIDEBAR_PANE_ID;

const groups = (node) => (node.kind === "pane" ? [] : [node.group, ...node.group.children.flatMap(groups)]);

/** Only the names and the sizes. */
function short(node) {
  if (node.kind === "pane") return node.pane.id;
  const { id, direction, sizes, children } = node.group;
  return { id, direction, sizes, children: children.map(short) };
}

/** As the canvas draws it. */
function drawn(node, explicit) {
  if (node.kind === "pane") return node.pane.id;
  const { id, direction, children } = node.group;
  const sizes = layouts.resolveGroupSizes(node.group, explicit[id]);
  return { id, direction, sizes, children: children.map((child) => drawn(child, explicit)) };
}

for (let count = Number(values.stories); count > 0; count--) {
  let layout = layouts.createWorkspaceLayoutWithExplorerSidebar();
  const explicit = {};
  const steps = [];
  const main = () => layouts.resolveMainSplitTree(layout.root, explorerSidebarPaneId);
  // Named as the port names them.
  const createNodeId = (prefix) => {
    const taken = new Set([...layouts.collectAllPanesIncludingHidden(layout.root), ...groups(layout.root)].map((node) => node.id));
    let number = 1;
    while (taken.has(`${prefix}_${number}`) || `${prefix}_${number}` in explicit) number++;
    return `${prefix}_${number}`;
  };
  for (let left = 1 + Math.floor(random() * 14); left > 0; left--) {
    const pane = pick(layouts.collectAllPanes(layout.root)).id;
    const kind = pick(["split", "split", "split", "close", "focus", "resize"]);
    let told;
    if (kind === "split") {
      const position = pick(["left", "right", "top", "bottom"]);
      const input = { layout, targetPaneId: pane, position, createNodeId, maxTreeDepth: 5 };
      layout = layouts.splitPaneEmptyInLayout(input)?.layout ?? layout;
      told = { split: { pane, position } };
    } else if (kind === "close") {
      layout = layouts.closePaneInLayout({ layout, paneId: pane, explorerSidebarPaneId }) ?? layout;
      told = { close: pane };
    } else if (kind === "focus") {
      layout = layouts.focusPaneInLayout({ layout, paneId: pane }) ?? layout;
      told = { focus: pane };
    } else {
      const group = pick(groups(main()));
      if (!group) continue;
      const index = Math.floor(random() * (group.sizes.length - 1));
      const deltaRatio = Math.round((random() * 2 - 1) * 100) / 100;
      const sizes = computeResizeHandleSizes({ sizes: layouts.resolveGroupSizes(group, explicit[group.id]), index, deltaRatio });
      explicit[group.id] = layouts.clampNormalizedSizes(sizes);
      told = { resize: { group: group.id, index, by: deltaRatio } };
    }
    const next = Object.fromEntries(["left", "right", "up", "down"].map((side) => [side, findAdjacentPane(layout.root, layout.focusedPaneId, side)]));
    steps.push({ ...told, root: short(layout.root), canvas: drawn(main(), explicit), focused: layout.focusedPaneId, next });
  }
  console.log(JSON.stringify(steps));
}
