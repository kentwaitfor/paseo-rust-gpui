// Writes down which shortcuts the original app runs for random keys, after random changes of a person, and what it
// shows of them, for the tests of paseo-shortcuts. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-shortcuts.mjs <clone> [--stories 100] [--seed 1] > ../paseo-shortcuts/tests/original-shortcuts.jsonl

import { existsSync } from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { clock, playTheClock, randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const file = (place) => ({ url: pathToFileURL(place).href, format: "module-typescript", shortCircuit: true });
const source = (place) => [`${place}.ts`, `${place}.tsx`, path.join(place, "index.ts")].find(existsSync);
registerHooks({
  resolve(name, context, next) {
    // The rest of what this one offers needs React.
    if (name === "@/keyboard") return file(path.join(app, "keyboard/internal/when.ts"));
    if (name.startsWith("@/")) return file(source(path.join(app, name.slice(2))));
    if (name.startsWith(".") && context.parentURL?.startsWith(pathToFileURL(app).href)) {
      return file(source(path.resolve(path.dirname(new URL(context.parentURL).pathname), name)));
    }
    return next(name, context);
  },
});
const original = (place) => import(pathToFileURL(path.join(app, place)).href);
const { createKeybindingRegistry, displayKeysFor } = await original("keyboard/internal/keybinding-registry.ts");
const { isCaptureComplete, normalizeCapturedCombo } = await original("keyboard/internal/capture.ts");
const { SHORTCUT_KEY_NAMES, heldModifiersFromEvent, keyboardEventToComboString } = await original("keyboard/shortcut-string.ts");
const { formatShortcut } = await original("utils/format-shortcut.ts");
const { CORE_BINDINGS } = await original("core-actions/internal/bindings.ts");
const { buildShortcutSections } = await original("core-actions/internal/sections.ts");
const { filterShortcutHelpSections } = await original("core-actions/internal/help-search.ts");
const keysAbout = await original("core-actions/internal/workspace-keys.ts");
const { default: texts, en = texts } = await original("i18n/resources/en.ts");

const random = randomFrom(Number(values.seed));
const chance = (part) => random() < part;
const pick = (list) => list[Math.floor(random() * list.length)];
const translate = (key) => key.split(".").reduce((of, name) => of?.[name], en) ?? key;

// What the keys of an American keyboard write. Others write other letters in the same places.
const places = {
  Minus: "-_", Equal: "=+", Backslash: "\\|", BracketLeft: "[{", BracketRight: "]}", Semicolon: ";:", Quote: "'\"",
  Comma: ",<", Period: ".>", Backquote: "`~", Slash: "/?",
};
for (const letter of "ABCDEFGHIJKLMNOPQRSTUVWXYZ") places[`Key${letter}`] = letter.toLowerCase() + letter;
[..."0123456789"].forEach((digit, at) => (places[`Digit${digit}`] = digit + ")!@#$%^&*("[at]));
const named = ["Enter", "Backspace", "Escape", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Tab", "Delete", "Home", "PageUp", "F5"];
const elsewhere = ["и", "И", "†", "“", "é", "ß", "Dead", "x", "p", "1", "&", "日本"];
const focuses = ["terminal", "message-input", "command-center", "editable", "browser", "other"];

const modifiers = () => ({ altKey: chance(0.2), ctrlKey: chance(0.4), metaKey: chance(0.4), shiftKey: chance(0.3) });
function anyPress() {
  const event = { ...modifiers(), repeat: chance(0.1) };
  if (chance(0.1)) return { ...event, key: " ", code: "Space" };
  if (chance(0.1)) return { ...event, key: "5", code: "Numpad5" };
  if (chance(0.2)) return { ...event, ...((key) => ({ key, code: key }))(pick(named)) };
  const code = pick(Object.keys(places));
  const key = chance(0.15) ? pick(elsewhere) : places[code][Number(event.shiftKey)];
  return { ...event, key, code };
}
/** The key that this asks for, nearly always. */
function pressFor(combo, isMac) {
  const parts = combo.split("+");
  const name = parts.pop();
  const has = (part) => parts.includes(part);
  const event = {
    altKey: has("Alt"),
    ctrlKey: has("Ctrl") || (has("Mod") && !isMac),
    metaKey: has("Cmd") || (has("Mod") && isMac),
    shiftKey: has("Shift") || (name === "?" && chance(0.8)),
    repeat: chance(0.05),
  };
  if (name === "Space") return { ...event, key: " ", code: "Space" };
  const wanted = name === "Digit" ? String(1 + Math.floor(random() * 9)) : name;
  const code = Object.keys(places).find((place) => places[place].toUpperCase().includes(wanted));
  if (!code) return { ...event, key: wanted, code: wanted };
  const key = chance(0.1) ? pick(elsewhere) : places[code][Number(event.shiftKey)];
  return { ...event, key, code: chance(0.1) ? pick(Object.keys(places)) : code };
}

/** The key, its place, and the first letters of what is held. */
const short = (event) => [
  event.key,
  event.code,
  ["ctrlKey", "altKey", "shiftKey", "metaKey", "repeat"].filter((name) => event[name]).map((name) => name[0]).join(""),
];

const names = SHORTCUT_KEY_NAMES;
function anyCombo() {
  if (chance(0.3)) return pick(CORE_BINDINGS).combo;
  const held = ["Mod", "Ctrl", "Alt", "Shift", "Cmd"].filter(() => chance(0.3));
  return [...held, pick(names)].join("+");
}
const anyKeys = () => Array.from({ length: pick([1, 1, 1, 2, 2, 3]) }, anyCombo).join(" ");
function anyChange() {
  if (chance(0.15)) return null;
  if (chance(0.1)) return pick(["", "Ctrl", "Ctrl+", "Hyper+K", "A+B", "ctrl+k", "Ctrl+K "]);
  return anyKeys();
}
function anyChanges() {
  // Often the same first key, so that keys come after each other.
  const first = anyCombo();
  const changes = {};
  for (let left = pick([0, 0, 1, 3, 12]); left > 0; left -= 1) {
    changes[pick(CORE_BINDINGS).id] = chance(0.3) ? `${first} ${anyCombo()}` : anyChange();
  }
  if (chance(0.05)) changes["plugin-key"] = "Ctrl+J";
  return changes;
}

const kinds = (conflicts) => conflicts.map((it) => [it.binding.id, it.conflictingBinding.id, it.kind]);
const words = ["", "cmd k", "command+k", "ctrl", "control+shift", "option", "tab", "WORKSPACE", " pane ", "⌘", "1-9", "text field", "esc", "nothing"];

playTheClock();
for (let story = 0; story < Number(values.stories); story += 1) {
  const platform = { isMac: chance(0.5), usesDesktopBindings: chance(0.7) };
  const options = { mac: platform.isMac, desktop: platform.usesDesktopBindings };
  const os = platform.isMac ? "mac" : "non-mac";
  const actions = [...new Set(CORE_BINDINGS.map((binding) => binding.actionId))];
  let declined = [];
  let absent = [];
  let ran;
  const changes = anyChanges();
  const registry = createKeybindingRegistry({
    actions: {
      canDispatch: (id) => !absent.includes(id),
      dispatch(id, input) {
        if (absent.includes(id) || declined.includes(id)) return false;
        ran = [id, input?.index ?? null];
        return true;
      },
    },
    scopes: { getActiveScopes: () => [] },
    initialOverrides: changes,
  });
  registry.registerBindings(CORE_BINDINGS);
  const steps = [];
  const press = async (event) => {
    const focusScope = pick(focuses);
    const context = { ...platform, focusScope: chance(0.6) ? "other" : focusScope, commandCenterOpen: chance(0.15) };
    ran = undefined;
    const outcome = registry.dispatchKeyDown(event, context);
    const said = outcome.handled ? outcome.binding.id : outcome.chordPending;
    steps.push({ press: short(event), focus: context.focusScope, center: context.commandCenterOpen, said, ran });
  };
  for (let left = 25; left > 0; left -= 1) {
    if (chance(0.1)) {
      absent = actions.filter(() => chance(0.1));
      declined = actions.filter(() => chance(0.1));
      steps.push({ absent, declined });
    }
    if (chance(0.05)) {
      const next = chance(0.5) ? { ...registry.getOverrides(), [pick(CORE_BINDINGS).id]: anyChange() } : anyChanges();
      registry.setOverrides(next);
      steps.push({ changes: next });
    }
    if (chance(0.03)) {
      registry.resetChord();
      steps.push({ forgets: true });
    }
    if (chance(0.3)) {
      await press(anyPress());
      continue;
    }
    const changed = registry.getBindings().filter((binding) => binding.isOverridden && binding.combo);
    const binding = pick(changed.length > 0 && chance(0.7) ? changed : registry.getBindings());
    for (const combo of (binding.combo || "A").split(" ")) {
      if (chance(0.2)) {
        const wait = pick([700, 1499, 1500, 2000]);
        await clock.advance(wait);
        steps.push({ wait });
      }
      await press(pressFor(combo, platform.isMac));
    }
  }

  const bindings = registry.getBindings();
  const shown = (keys) => keys && keys.map((combo) => formatShortcut(combo, os));
  const sections = buildShortcutSections({ bindings, platform, translate });
  const searched = [pick(words), pick(words)].map((query) => [
    query,
    filterShortcutHelpSections({ sections, query, shortcutOs: os }).map(({ id, title, rows }) => [
      id,
      title,
      rows.map((row) => [row.id, row.label, row.note ?? null, row.binding.id, shown(row.chord)]),
    ]),
  ]);
  const captures = Array.from({ length: 6 }, () => {
    const { id } = pick(CORE_BINDINGS);
    const keys = chance(0.1) ? pick(["", "Ctrl", "K+L"]) : anyKeys();
    const { canFire, conflicts } = registry.checkCapture(id, keys, options);
    return [id, keys, canFire ? kinds(conflicts).map(([, ...other]) => other) : null];
  });
  const written = Array.from({ length: 6 }, () => {
    const event = anyPress();
    const binding = pick(CORE_BINDINGS);
    const combo = keyboardEventToComboString(event);
    const kept = combo && [normalizeCapturedCombo({ defaultCombo: binding.combo }, combo), isCaptureComplete({ defaultCombo: binding.combo }, [combo])];
    return { press: short(event), id: binding.id, combo, held: heldModifiersFromEvent(event), kept };
  });
  const about = {
    keys: actions.map((id) => shown(displayKeysFor(bindings, id, platform))),
    numbers: keysAbout.getWorkspaceIndexJumpModifierKey(platform, bindings),
    release: [1, -1].map((delta) => keysAbout.getWorkspaceSwitcherReleaseModifier({ delta, platform, bindings })),
    cycle: keysAbout.getWorkspaceSwitcherCycleKey({ platform, bindings }),
    conflicts: kinds(registry.getConflicts(options)),
  };
  const line = { mac: platform.isMac, desktop: platform.usesDesktopBindings, changes, steps, searched, captures, written, ...about };
  process.stdout.write(`${JSON.stringify(line)}\n`);
}
