// Uses xterm.js as Paseo sets it up with random mouse movements and output, and writes down what is
// in view, what is selected and what goes to the program. Needs `npm ci` in parity. No window opens.
//
//   node record-mouse.mjs <file> [--stories 60] [--seed 1]
//
// The Rust side reads it with
//   PASEO_MOUSE=<file> cargo test -p paseo-terminal --test mouse -- --ignored

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { parseArgs } from "node:util";

const { positionals: [file], values } = parseArgs({ allowPositionals: true, options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } } });
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");

let state = Number(values.seed) * 7919 + 1;
const random = (below) => {
  state = (Math.imul(state, 1103515245) + 12345) >>> 0;
  return Math.floor((state / 2 ** 32) * below);
};
const pick = (list) => list[random(list.length)];
const maybe = (one, of) => random(of) < one;

const E = "\x1b";
const pieces = ["word", "a", "(two)", "x=[1,2]", "'it'", " ", "  ", "   ", "\t", "中文", "語", "👍", "👨‍👩‍👧", "e\u0301", "\u00a0", "/usr/lib/some-long-name.txt", "\r\n", "\r\n", "\r\n\r\n", `${E}[3C`, `${E}[K`, `${E}[31mred${E}[m`];
const text = (length) => Array.from({ length }, () => pick(pieces)).join("");
const modes = [`${E}[?1000h`, `${E}[?1002h`, `${E}[?1003h`, `${E}[?9h`, `${E}[?1000l`, `${E}[?1006h`, `${E}[?1006h`, `${E}[?1016h`, `${E}[?1h`, `${E}[?1049h`, `${E}[?1049l`, `${E}[3J`, `${E}[2J`, `${E}c`];

function story() {
  const size = [8 + random(16), 3 + random(6)];
  const held = () => ({ shift: maybe(1, 6), alt: maybe(1, 6), control: maybe(1, 10) });
  // In points, and also outside. A browser knows no parts of them.
  const at = () => [random(size[0] * 8 + 24) - 12, random(size[1] * 15 + 80) - 40];
  // One side at a time, so that there is a record of what came of it.
  const steps = [{ resize: [16, size[1]] }, { resize: [...size] }, { write: text(10 + random(80)) }];
  if (maybe(1, 3)) steps.push({ write: pick(modes) + pick(modes) + text(5) });
  for (let count = 0; count < 12; count++) {
    const kind = random(10);
    if (kind < 5) {
      const place = at();
      const [button, clicks, keys] = [maybe(1, 8) ? 1 + random(2) : 0, 1 + random(4), held()];
      for (let click = 1; click <= clicks; click++) {
        steps.push({ press: place, button, clicks: click, ...keys });
        if (click === clicks) for (let moves = random(4); moves > 0; moves--) steps.push({ move: at(), button, ...keys }, ...(maybe(1, 2) ? [{ tick: true }, { tick: true }] : []));
        steps.push({ release: maybe(1, 2) ? place : at(), button, ...keys });
      }
    } else if (kind < 7) for (let turns = 1 + random(4); turns > 0; turns--) steps.push({ wheel: at(), down: pick([120, -120, -120, -240, 7, -13, 40]), ...held() });
    else if (kind < 8) steps.push({ move: at(), button: null, ...held() });
    else if (kind < 9) steps.push({ write: maybe(1, 4) ? pick(modes) : text(random(20)) });
    else steps.push({ resize: maybe(1, 2) ? [size[0], (size[1] = 3 + random(6))] : [(size[0] = 8 + random(16)), size[1]] });
  }
  return steps;
}

const browser = await chromium.launch();
let lines = [];
try {
  const plans = [false, true].map((mac) => [mac, Array.from({ length: Math.ceil(Number(values.stories) / 2) }, story)]);
  lines = (await Promise.all(plans.map(async ([mac, stories]) => {
    const lines = [];
    const page = await browser.newPage();
    await page.addInitScript((mac) => {
      Object.defineProperty(navigator, "platform", { get: () => (mac ? "MacIntel" : "Linux x86_64") });
      // A selection scrolls every 50 ms, which would be random here.
      const real = window.setInterval.bind(window);
      globalThis.intervals = new Map();
      window.setInterval = (run, time, ...rest) => (time === 50 ? (intervals.set(-1, run), -1) : real(run, time, ...rest));
      const clear = window.clearInterval.bind(window);
      window.clearInterval = (id) => (id === -1 ? intervals.delete(-1) : clear(id));
    }, mac);
    await page.goto("about:blank");
    await page.setContent("<body style='margin:0'><div id=at style='position:absolute;left:100px;top:100px;width:600px;height:400px'></div>");
    await page.addStyleTag({ path: path.join(path.dirname(require.resolve("@xterm/xterm/package.json")), "css/xterm.css") });
    for (const name of ["@xterm/xterm", "@xterm/addon-unicode-graphemes"]) await page.addScriptTag({ path: require.resolve(name) });
    for (const steps of stories) lines.push(JSON.stringify({ mac, ...(await page.evaluate(play, steps)) }));
    return lines;
  }))).flat();
} finally {
  await browser.close();
}
writeFileSync(file, lines.join("\n") + "\n");
console.log(`${lines.length} stories in ${file}`);

/** Runs in the page. */
async function play(steps) {
  globalThis.terminal?.dispose();
  intervals.clear();
  const terminal = (globalThis.terminal = new Terminal({ cols: 80, rows: 24, allowProposedApi: true, cursorBlink: true, cursorStyle: "bar", fontFamily: "monospace", fontSize: 13, lineHeight: 1, macOptionIsMeta: true, scrollbar: { width: 8 }, scrollback: 20 }));
  terminal.loadAddon(new UnicodeGraphemesAddon.UnicodeGraphemesAddon());
  terminal.unicode.activeVersion = "15-graphemes";
  terminal.open(document.getElementById("at"));
  terminal.resize(16, 5);
  const core = terminal._core;
  let sent = [];
  terminal.onData((data) => sent.push(data));
  let forgotten = 0;
  let resets = 0;
  // The selection listens to the buffer in use in the same way.
  const count = (buffer) => buffer.lines.onTrim((amount) => (forgotten += amount));
  let { normal, alt } = core._bufferService.buffers;
  let counting = count(core.buffer);
  core._bufferService.buffers.onBufferActivate(({ activeBuffer }) => {
    counting.dispose();
    // A reset makes new ones.
    if (activeBuffer !== normal && activeBuffer !== alt) {
      resets += 1;
      ({ normal, alt } = core._bufferService.buffers);
    }
    counting = count(activeBuffer);
  });
  terminal.focus();
  const screen = terminal.element.querySelector(".xterm-screen");
  const frame = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  const dump = () => {
    const { buffer } = core;
    const { mouseTrackingMode, applicationCursorKeysMode } = terminal.modes;
    const rows = [];
    for (let y = 0; y < buffer.lines.length; y++) {
      const line = buffer.lines.get(y);
      const cells = Array.from({ length: terminal.cols }, (_, x) => (line.getWidth(x) === 0 ? 0 : line.getWidth(x) === 2 ? [line.getString(x)] : line.getString(x)));
      while (cells.at(-1) === "") cells.pop();
      rows.push(line.isWrapped ? { continues: cells } : cells);
    }
    // It depends on the number of columns, because the page is drawn without WebGL.
    const { cell } = core._renderService.dimensions.css;
    return { cell: [cell.width, cell.height], size: [terminal.cols, terminal.rows], history: buffer.ybase, forgotten, resets, rows, cursor: [buffer.x, buffer.y], tracking: mouseTrackingMode, encoding: core.mouseStateService.activeEncoding, applicationCursor: applicationCursorKeysMode, fullScreen: buffer === core._bufferService.buffers.alt };
  };
  const event = (type, [x, y], step, more = {}) => {
    const box = screen.getBoundingClientRect();
    const init = { bubbles: true, cancelable: true, view: window, clientX: box.left + x, clientY: box.top + y, shiftKey: step.shift, altKey: step.alt, ctrlKey: step.control, ...more };
    // Outside of the terminal something else is under the mouse.
    const over = x >= 0 && y >= 0 && x < box.width && y < box.height;
    const Kind = type === "wheel" ? WheelEvent : MouseEvent;
    (over || type !== "mousemove" && type !== "mouseup" ? screen : document.body).dispatchEvent(new Kind(type, init));
    return over;
  };
  const played = [];
  await frame();
  const first = dump();
  for (const step of steps) {
    if (step.resize && step.resize[0] === terminal.cols && step.resize[1] === terminal.rows) continue;
    const button = step.button ?? 0;
    const bit = [1, 4, 2][button];
    if (step.write !== undefined) {
      await new Promise((done) => terminal.write(step.write, done));
      await frame();
      step.output = dump();
    } else if (step.resize) {
      terminal.resize(...step.resize);
      await frame();
      step.output = dump();
    } else if (step.press) {
      event("mousedown", step.press, step, { button, buttons: bit, detail: step.clicks });
      if (button === 2) event("contextmenu", step.press, step, { button, buttons: bit });
    }
    else if (step.move) step.over = event("mousemove", step.move, step, { button: 0, buttons: step.button === null ? 0 : bit });
    else if (step.release) event("mouseup", step.release, step, { button, buttons: 0 });
    else if (step.wheel) event("wheel", step.wheel, step, { deltaY: step.down, wheelDeltaY: -step.down, deltaMode: 0 });
    else for (const run of intervals.values()) run();
    // On a full screen that got narrower, xterm.js still copies what is out of sight.
    if (step.output && core.buffer.lines.get(0).length > terminal.cols) break;
    // Before its first row and after its last one, it reads rows that are long gone.
    const { selectionStart, selectionEnd } = core._selectionService._model;
    if (selectionStart?.[1] < 0 || selectionEnd?.[1] < 0) break;
    const { selectionStart: from, selectionEnd: to } = core._selectionService;
    if (Math.max(from?.[1] ?? 0, to?.[1] ?? 0) >= core.buffer.lines.length) break;
    const slider = terminal.element.querySelector(".xterm-vertical .xterm-slider").style;
    const needed = core.buffer.lines.length > terminal.rows;
    const { scrollTop } = core._viewport._scrollableElement.getScrollPosition();
    played.push({ ...step, then: { first: core.buffer.ydisp, selected: terminal.getSelection(), sent: sent.join(""), place: scrollTop, slider: needed ? [parseFloat(slider.top), parseFloat(slider.height)] : null } });
    sent = [];
  }
  return { first, steps: played };
}
