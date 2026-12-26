// Searches in random output with xterm.js and its add-on, as Paseo sets them up, and writes down what
// is found, selected and in view. Needs `npm ci` in parity. No window opens.
//
//   node record-search.mjs <file> [--stories 60] [--seed 1]
//
// The Rust side reads it with
//   PASEO_SEARCH=<file> cargo test -p paseo-terminal --test search -- --ignored
//
// A few in a thousand differ: before it searches again, marks can be some rows off after a program
// used the full screen, and the view after a program erased a small history and filled it at once.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { parseArgs } from "node:util";

import { originalDaemon } from "../../parity/src/daemon.ts";
import { randomFrom } from "./played.mjs";

const { positionals: [file], values } = parseArgs({ allowPositionals: true, options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } } });
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");

const chance = randomFrom(Number(values.seed));
const random = (below) => Math.floor(chance() * below);
const pick = (list) => list[random(list.length)];

const E = "\x1b";
const pieces = ["needle", "Needle", "NEEDLE", "need", "le", "a", "aa", "A", "b.c", " ", " ", "  ", "\t", "中", "中文", "👍", "👍", "e\u0301", "É", "é", "İ", "ß", "ΑΣ", "\u00a0", "x".repeat(30), "\r\n", "\r\n", "\r\n", "\r\n\r\n", `${E}[3C`, `${E}[31m`, `${E}[K`];
const wanted = ["needle", "Need", "e", "a", "aa", "A", "aaa", "中", "中文", "👍", "é", "e\u0301", "İ", "i", "ß", "ας", " ", "  ", "le n", ".", "b.c", "x", "xxxx", "dlea", "none", ""];
const output = (most) => Array.from({ length: 1 + random(most) }, () => pick(pieces)).join("");

function story() {
  const start = [4 + random(24), 3 + random(6)];
  const size = [...start];
  const steps = [{ write: output(80) }];
  let text = pick(wanted);
  for (let count = 0; count < 10; count++) {
    const kind = random(14);
    if (kind < 2) text = pick(wanted);
    if (kind < 8) steps.push({ search: text, way: kind < 2 ? "typed" : pick(["next", "next", "previous"]) });
    else if (kind < 9) steps.push({ write: output(30) });
    else if (kind < 10) steps.push({ write: pick([`${E}[?1049h`, `${E}[?1049l`, `${E}[3J`, `${E}c`]) + output(8) });
    else if (kind < 11) steps.push({ select: [random(size[0]), random(4), random(20)] });
    else if (kind < 12) steps.push({ scroll: random(12) - 8 });
    else if (kind < 13) steps.push({ stop: true });
    else steps.push({ resize: random(2) ? [size[0], (size[1] = 3 + random(6))] : [(size[0] = 4 + random(24)), size[1]] });
    if (random(5) === 0) steps.push({ wait: true });
  }
  return { size: start, history: pick([5, 20, 1000]), steps };
}

/** The add-on is only in the bundle of the web app. */
function addOn() {
  const folder = path.join(originalDaemon().cwd, "dist/server/web-ui/_expo/static/js/web");
  const name = readdirSync(folder).find((name) => /^terminal-pane-.*\.js$/.test(name));
  const modules = readFileSync(path.join(folder, name), "utf8").split(/^(?=__d\()/m);
  return modules.find((code) => code.includes('"SearchAddon"'));
}

const stories = Array.from({ length: Number(values.stories) }, story);
const browser = await chromium.launch();
const lines = [];
try {
  const page = await browser.newPage();
  page.on("pageerror", (error) => console.error(String(error)));
  await page.setContent("<body>");
  await page.addStyleTag({ path: path.join(path.dirname(require.resolve("@xterm/xterm/package.json")), "css/xterm.css") });
  for (const name of ["@xterm/xterm", "@xterm/addon-unicode-graphemes"]) await page.addScriptTag({ path: require.resolve(name) });
  await page.addScriptTag({ content: `globalThis.search = {}; const __d = (define) => define(globalThis, null, null, null, null, search); ${addOn()}` });
  await page.addScriptTag({ content: String(play) });
  // Many at a time, because each one waits for the add-on.
  for (let at = 0; at < stories.length; at += 40) {
    const some = stories.slice(at, at + 40);
    const seen = await page.evaluate((some) => Promise.all(some.map(play)), some);
    some.forEach((story, index) => lines.push(JSON.stringify({ ...story, seen: seen[index] })));
  }
} finally {
  await browser.close();
}
writeFileSync(file, lines.join("\n") + "\n");
console.log(`${lines.length} searches in ${file}`);

/** Runs in the page. What it does around the add-on is what Paseo's `TerminalEmulatorRuntime` does. */
async function play({ size: [cols, rows], history, steps }) {
  const terminal = new Terminal({ cols, rows, allowProposedApi: true, fontFamily: "monospace", fontSize: 13, scrollbar: { width: 8 }, scrollback: history });
  terminal.loadAddon(new UnicodeGraphemesAddon.UnicodeGraphemesAddon());
  terminal.unicode.activeVersion = "15-graphemes";
  const element = document.createElement("div");
  // Out of sight, it would not take over a new size.
  element.style.cssText = "position: absolute; top: 0; left: 0; width: 600px";
  document.body.append(element);
  terminal.open(element);
  // After this the terminal knows how far it can scroll.
  const frame = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  await frame();
  let addOn = null;
  let found = { resultIndex: -1, resultCount: 0 };
  let query = "";
  let refresh = null;
  const seen = [];
  // Two accidents of how xterm.js keeps its rows, which the port does not follow: rows that are gone can
  // still be read behind the last one, and what stands before the first one depends on where in its
  // array the terminal began.
  const tidy = () => {
    const { lines } = terminal._core.buffer;
    const { _array: array, maxLength: most } = lines;
    const place = (row) => (lines._startIndex + row) % most;
    for (let row = lines.length; row < most; row++) array[place(row)] = undefined;
    if (lines.length === most) {
      const rows = Array.from({ length: most }, (_, row) => lines.get(row));
      lines._startIndex = most - 1;
      rows.forEach((line, row) => (array[place(row)] = line));
    }
  };
  for (const step of steps) {
    tidy();
    if (step.write !== undefined) {
      const buffer = terminal.buffer.active;
      // The add-on keeps what it read for 15 seconds, or until the cursor is elsewhere. So it misses
      // output after which the cursor is where it was, which the port does not follow.
      addOn?._lineCache.value._destroyLinesCache();
      const anchor = query && found.resultCount > 0 ? terminal.registerMarker(buffer.viewportY - buffer.baseY - buffer.cursorY) : null;
      await new Promise((done) => {
        const heard = terminal.onWriteParsed(() => {
          heard.dispose();
          if (anchor && !anchor.isDisposed) terminal.scrollToLine(anchor.line);
          anchor?.dispose();
          done();
        });
        terminal.write(step.write);
      });
    } else if (step.search !== undefined) {
      query = step.search;
      if (!addOn) {
        addOn = new search.SearchAddon({ highlightLimit: 20000 });
        terminal.loadAddon(addOn);
        addOn.onDidChangeResults((result) => (found = result));
        // It waits for 200 ms, which would be random here.
        refresh = null;
        const real = addOn._updateMatches.bind(addOn);
        addOn._updateMatches = () => (refresh = real);
      }
      const color = "#b58900";
      const options = { regex: false, caseSensitive: false, incremental: step.way === "typed", decorations: { matchBorder: color, matchOverviewRuler: color, activeMatchBorder: color, activeMatchColorOverviewRuler: color } };
      // It fails where it miscounts so much that a match begins before its row.
      try {
        if (step.way === "next") addOn.findNext(query, options);
        else addOn.findPrevious(query, options);
      } catch {
        break;
      }
    } else if (step.stop) {
      query = "";
      addOn?.dispose();
      addOn = null;
      refresh = null;
      found = { resultIndex: -1, resultCount: 0 };
    } else if (step.select) terminal.select(...step.select);
    else if (step.scroll) terminal.scrollLines(step.scroll);
    else if (step.resize) terminal.resize(...step.resize);
    else if (step.wait && refresh) {
      refresh();
      refresh = null;
      await new Promise((done) => setTimeout(done, 300));
    }
    await frame();
    // On a full screen that got smaller, xterm.js still keeps what is out of sight. And what is
    // selected after the last row are rows that are long gone.
    const { lines } = terminal._core.buffer;
    if (terminal.buffer.active.type === "alternate" && lines.length > terminal.rows) break;
    const { selectionStart: from, selectionEnd: to } = terminal._core._selectionService;
    if (Math.max(from?.[1] ?? 0, to?.[1] ?? 0) >= lines.length) break;
    const place = terminal.getSelectionPosition();
    const { active } = terminal.buffer;
    const marks = active.type === "normal" ? [...terminal._core._decorationService.decorations] : [];
    const shown = marks.map(({ marker, options }) => [marker.line, options.x, options.width, options.layer === "top"]);
    seen.push({ found: [found.resultIndex, found.resultCount], selected: place ? [place.start.y, place.start.x, place.end.y, place.end.x] : null, row: active.viewportY, marks: shown });
  }
  terminal.dispose();
  element.remove();
  return seen;
}
