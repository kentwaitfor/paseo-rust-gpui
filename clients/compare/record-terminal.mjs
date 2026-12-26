// Asks the original what keys and the mouse send, for every key with every modifier, and which modes
// it finds in random output. The Rust client has to say the same: see
// paseo-terminal/tests/original.rs.
//
//   node record-terminal.mjs <file> [--seed 1]
//
// Keys go through xterm.js, which draws the terminals of the original app, or through Paseo's
// protocol package.

import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { seed: { type: "string", default: "1" } },
});
const parity = new URL("../../parity/package.json", import.meta.url);
const require = createRequire(parity);
const original = (name) => import(pathToFileURL(require.resolve(name)).href);
const { encodeTerminalKeyInput } = await original("@getpaseo/protocol/terminal-key-input");
const { TerminalInputModeTracker } = await original("@getpaseo/protocol/terminal-input-mode");
const { evaluateKeyboardEvent, MouseStateService } = await fromXterm();

/** xterm.js publishes these parts only as source. */
async function fromXterm() {
  const typescript = require("typescript");
  const source = new URL("node_modules/@xterm/xterm/src/", parity);
  const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-xterm-"));
  const options = { module: "CommonJS", target: "ES2022", isolatedModules: true, experimentalDecorators: true };
  const compile = (file) => {
    const out = path.join(folder, file.replace(/\.ts$/, ".js"));
    const code = readFileSync(new URL(file, source), "utf8");
    mkdirSync(path.dirname(out), { recursive: true });
    const { outputText } = typescript.transpileModule(code, { compilerOptions: options });
    writeFileSync(out, outputText);
    for (const [, next] of outputText.matchAll(/require\("(\.[^"]+)"\)/g)) {
      const nextFile = `${path.posix.join(path.posix.dirname(file), next)}.ts`;
      if (!done.has(nextFile)) done.add(nextFile) && compile(nextFile);
    }
  };
  const done = new Set();
  try {
    for (const file of ["common/input/Keyboard.ts", "common/services/MouseStateService.ts"]) compile(file);
    writeFileSync(path.join(folder, "package.json"), "{}");
    return {
      ...require(path.join(folder, "common/input/Keyboard.js")),
      ...require(path.join(folder, "common/services/MouseStateService.js")),
    };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** The name of a key, its number in browsers, and what it types with Shift on an American keyboard. */
const NAMED = {
  Enter: 13, Tab: 9, Backspace: 8, Escape: 27, ArrowUp: 38, ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39,
  Home: 36, End: 35, Insert: 45, Delete: 46, PageUp: 33, PageDown: 34,
};
for (let key = 1; key <= 12; key++) NAMED[`F${key}`] = 111 + key;
const TYPING = { " ": [32, " "] };
for (const letter of "abcdefghijklmnopqrstuvwxyz") {
  TYPING[letter] = [letter.toUpperCase().charCodeAt(0), letter.toUpperCase()];
}
[...")!@#$%^&*("].forEach((shifted, digit) => (TYPING[digit] = [48 + digit, shifted]));
[[";", 186, ":"], ["=", 187, "+"], [",", 188, "<"], ["-", 189, "_"], [".", 190, ">"], ["/", 191, "?"], ["`", 192, "~"],
  ["[", 219, "{"], ["\\", 220, "|"], ["]", 221, "}"], ["'", 222, '"']].forEach(([key, ...rest]) => (TYPING[key] = rest));

const CODES = { "-": "Minus" };
const RESULTS = [null, "select-all", "page-up", "page-down"];
const lines = [];
const both = [false, true];
const modifiers = Array.from({ length: 16 }, (_, bits) => ({
  shift: !!(bits & 1), alt: !!(bits & 2), ctrl: !!(bits & 4), meta: !!(bits & 8),
}));

for (const held of modifiers) {
  for (const cursor of both) {
    for (const mac of both) {
      for (const [key, number] of [...Object.entries(NAMED), ...Object.entries(TYPING)]) {
        const [keyCode, shifted] = Array.isArray(number) ? number : [number, key];
        const event = {
          type: "keydown", keyCode, key: held.shift ? shifted : key, code: CODES[key] ?? `Digit${key}`,
          shiftKey: held.shift, altKey: held.alt, ctrlKey: held.ctrl, metaKey: held.meta,
        };
        const result = evaluateKeyboardEvent(event, cursor, mac, true);
        // A space comes with the event that follows.
        const follows = key === " " && !held.alt && !held.ctrl && !held.meta ? " " : null;
        const does = RESULTS[result.type];
        lines.push({ xterm: { key, text: event.key, held, cursor, mac }, sends: result.key ?? follows, does });
      }
    }
  }
}

const MODES = [{}, { applicationCursorKeys: true }, { kittyKeyboardFlags: 7 }, { win32InputMode: true },
  { kittyKeyboardFlags: 1, win32InputMode: true }].map((modes) => ({ ...new TerminalInputModeTracker().getState(), ...modes }));
const CHARACTERS = [...Object.keys(TYPING), ..."@^_?{é語ßǅ", "😀"];
for (const held of modifiers) {
  for (const modes of MODES) {
    for (const key of [...Object.keys(NAMED), ...CHARACTERS]) {
      lines.push({ paseo: { key, held, modes }, sends: encodeTerminalKeyInput({ key, ...held }, { inputMode: modes }) });
    }
  }
}

const random = randomFrom(Number(values.seed));
const PIECES = ["\x1b", "[", "\x1b[", "?", ">", "=", "<", "u", "h", "l", ";", "0", "1", "3", "7", "2004", "9001", "25",
  "text", "é", "\x1b[>1u", "\x1b[<u", "\x1b[=5;1u", "\x1b[?1h", "\x1b[?2004;1l", "\x1bc", "\x1b[?u", "\x1b[0m"];
const upTo = (most) => 1 + Math.floor(random() * most);
/** What programs wrote, and the modes after each piece. Flags can be too large for JSON, so they are text. */
function follow(story) {
  const tracker = new TerminalInputModeTracker();
  const outputs = story.map((output) => {
    tracker.feed(output);
    const { kittyKeyboardFlags, ...modes } = tracker.getState();
    return { output, modes: { ...modes, kittyKeyboardFlags: String(kittyKeyboardFlags) } };
  });
  lines.push({ outputs });
}
// Flags that are larger than 32 bits, 53 bits, what JavaScript writes with all digits, and every number.
for (const flags of ["9001200425", "90012004200490012", "9001200420049001200425", "9".repeat(400)]) {
  follow([`\x1b[>${flags}u`, `\x1b[=${flags};1u`, "\x1b[<u"]);
}
for (let story = 0; story < 3000; story++) {
  follow(Array.from({ length: upTo(5) }, () => Array.from({ length: upTo(8) }, () => PIECES[upTo(PIECES.length) - 1]).join("")));
}

const mouse = new MouseStateService();
const ACTIONS = { up: 0, down: 1, move: 32 };
for (const protocol of ["NONE", "X10", "VT200", "DRAG", "ANY"]) {
  for (const encoding of ["DEFAULT", "SGR", "SGR_PIXELS"]) {
    mouse.activeProtocol = protocol;
    mouse.activeEncoding = encoding;
    for (const held of modifiers.slice(0, 8)) {
      for (const button of [0, 1, 2, 3, 4]) {
        for (const action of Object.keys(ACTIONS)) {
          // The service that calls this one refuses them.
          if ((button === 4 && action === "move") || (button === 3 && action !== "move")) continue;
          const event = { col: 5, row: 10, x: 35, y: 160, button, action: ACTIONS[action], ...held };
          const wanted = mouse.areMouseEventsActive && mouse.restrictMouseEvent(event);
          // Reports as bytes leave xterm.js by a way that Paseo's app does not listen to.
          const sends = wanted && encoding !== "DEFAULT" ? mouse.encodeMouseEvent(event) : null;
          lines.push({ mouse: { protocol, encoding, held, button, action }, sends });
        }
      }
    }
  }
}

writeFileSync(positionals[0], lines.map((line) => `${JSON.stringify(line)}\n`).join(""));
