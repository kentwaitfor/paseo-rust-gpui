// Writes down how the original app reads, changes and writes back random choices of a person, for the
// tests of paseo-settings. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-settings.mjs <clone> [--stories 200] [--seed 1] > ../paseo-settings/tests/original-settings.jsonl

import { createRequire, registerHooks } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "200" }, seed: { type: "string", default: "1" }, phone: { type: "boolean" } },
});
const packages = path.join(path.resolve(positionals[0]), "packages");
const app = path.join(packages, "app/src");
const parity = createRequire(new URL("../../parity/package.json", import.meta.url));
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
const file = (place) => ({ url: pathToFileURL(place).href, shortCircuit: true });
const module = (text) => ({ url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true });
const source = (place) => [`${place}.ts`, `${place}.tsx`, path.join(place, "index.ts")].find(existsSync);
registerHooks({
  resolve(name, context, next) {
    if (name === "react-native") return module(`export const Platform = { OS: "web", select: (of) => of.web ?? of.default };`);
    if (["@/constants/platform", "./platform"].includes(name)) return module(`export const isNative = ${Boolean(values.phone)}, isWeb = !isNative;`);
    if (name === "@/plugins/themes/palette") return module(`import { z } from "zod"; export const pluginThemeSnapshotSchema = z.any();`);
    if (name === "./model") return module(`export const displayPercent = null, resolveUsageSnapshot = null;`);
    if (name === "zod") return file(protocol.resolve(name));
    if (name === "@getpaseo/highlight/themes") return file(path.join(packages, "highlight/src/themes.ts"));
    if (name.startsWith("@getpaseo/protocol/")) return file(parity.resolve(name));
    if (name.startsWith("@/")) return file(source(path.join(app, name.slice(2))));
    if (name.startsWith(".") && context.parentURL?.startsWith(pathToFileURL(packages).href)) {
      const place = source(path.resolve(path.dirname(new URL(context.parentURL).pathname), name.replace(/\.js$/, "")));
      if (place) return file(place);
    }
    return next(name, context);
  },
});
const original = await import(pathToFileURL(path.join(app, "hooks/use-settings/storage.ts")).href);

console.warn = () => {};
const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];
const odd = (good) => (chance(0.85) ? pick(good) : pick([null, 7, "newer", "", true, [], {}, "12"]));
const yes = [true, false];
const size = [8, 9, 10, 11, 14, 15, 15.9, 16, 21, 22, 23, "13", " 0x10 ", "1e1", "-3", "12px", "", " "];
const font = ["", "Inter", " Inter ", "'A B', serif", "'open", "a;b", "a(b)", "a\\", "a\\'b", "'a(b)'", "\u0001", "x".repeat(200), "x".repeat(201), "a/b", "\u0085a\ufeff"];
const width = ["default", "wide", "full", 100, 600, 900.5, 5000, "700"];
const fields = {
  theme: ["light", "dark", "auto", "zinc", "midnight", "claude", "ghostty", "nikus", "pureBlack", "plugin"],
  uiFontFamily: font,
  monoFontFamily: font,
  uiBaseFontSize: size,
  uiFontSize: [...size, 24, 25],
  contentFontSize: size,
  codeFontSize: size,
  contentWidth: width,
  contentMaxWidth: width,
  syntaxTheme: ["github", "catppuccin", "dracula", "tokyo-night", "one", "nord", "gruvbox", "solarized"],
  sendBehavior: ["interrupt", "interrupt", "steer", "queue"],
  sendShortcut: ["enter", "mod-enter"],
  serviceUrlBehavior: ["ask", "in-app", "external"],
  terminalScrollbackLines: [0, 500, 10000, 2e6, -4, "3000", "1_000"],
  workspaceTitleSource: ["title", "branch"],
  sidebarWorkspaceTrailing: ["diff", "timestamp", "none"],
  autoExpandReasoning: yes,
  chatDisplay: ["full", "collapseToolCalls", "collapseTurns"],
  toolCallDetailLevel: ["overview", "detailed", "concise"],
  compactToolCalls: yes,
  chatOutlineEnabled: yes,
  vimKeybindings: yes,
  pullRequestOpenLocation: ["main", "side", "explorer"],
  sidebarFooterItems: [
    [{ key: "usage", visible: false }],
    [{ key: "plugin:a:b", visible: true, more: 1 }, { key: "usage", visible: true }],
    [{ key: "usage", visible: "no" }],
    [{ key: "usage" }],
  ],
};
const known = [...Object.keys(fields).filter((name) => !["uiFontSize", "contentMaxWidth", "toolCallDetailLevel", "compactToolCalls"].includes(name)), "openInSidePane"];
const some = (names, share, make) => Object.fromEntries(names.filter(() => chance(share)).map((name) => [name, make(name)]));
const panes = ["explorerFiles", "diffs", "explorerChanges", "changesLinks", "chatFiles", "diffFiles", "subagents", "pullRequests"];
const blob = () => {
  if (chance(0.04)) return pick(["{", "null", "[]", "7", '"text"']);
  const share = pick([0.2, 0.6, 1]);
  const pane = chance(0.5) ? { openInSidePane: some(panes, 0.4, () => (chance(0.95) ? pick(yes) : 7)) } : {};
  return JSON.stringify({ ...some(Object.keys(fields), share, (name) => odd(fields[name])), ...pane, ...(chance(0.3) ? { newer: { kept: 1 } } : {}) });
};
const shown = (settings) => Object.fromEntries(known.map((name) => [name, settings[name]]));

for (let count = Number(values.stories); count > 0; count--) {
  const kept = {};
  if (chance(0.8)) kept["@paseo:app-settings"] = blob();
  if (chance(0.3)) kept["@paseo:settings"] = blob();
  if (chance(0.5)) kept["@paseo:settings-migrations"] = pick(['{"applied":["steer-default"]}', '{"applied":["steer-default","mobile-content-16"]}', '{"applied":["newer"]}', '{"applied":[7]}', '{"applied":[],"more":1}', "{"]);
  const now = { ...kept };
  const writes = [];
  const storage = {
    getItem: async (name) => now[name] ?? null,
    setItem: async (name, text) => {
      writes.push(name);
      now[name] = text;
    },
    removeItem: async (name) => {
      delete now[name];
    },
  };
  const read = await original.loadAppSettingsFromStorage({ storage });
  const after = () => ({ settings: shown(JSON.parse(now["@paseo:app-settings"])), newer: JSON.parse(now["@paseo:app-settings"])?.newer ?? null });
  const story = { kept, read: shown(read), writes: [...writes], migrations: JSON.parse(now["@paseo:settings-migrations"]) };
  // What one screen changes, and what stays beside it.
  const name = pick(known.filter((name) => name !== "openInSidePane" && name !== "sidebarFooterItems" && !name.endsWith("Size") && !name.endsWith("Family") && name !== "contentWidth" && name !== "terminalScrollbackLines"));
  const value = pick(fields[name]);
  let state = read;
  const queryClient = { getQueryData: () => state, setQueryData: (_, next) => (state = next) };
  await original.saveAppSettings({ queryClient, updates: { [name]: value }, deps: { storage } });
  story.change = { [name]: value };
  story.then = after();
  console.log(JSON.stringify(story));
}
