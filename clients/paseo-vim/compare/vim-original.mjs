// What Vim's keys do in the package that Paseo uses, for `tests/original.rs`. Each line is a text, the keys, and what was
// different after each of them. The first line is about the letters. Needs `npm ci` in parity.
//
// node vim-original.mjs <a folder with CodeMirror's packages and @replit/codemirror-vim in node_modules> [seed] [count]
//   [a file with cases of one's own: ["text", "keys"] in each line]
//
// tests/original.jsonl is from seed 1, count 100 and cases.jsonl. `VIM_CASES=<file> cargo test -p paseo-vim` reads another.

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";
import { randomCase, split } from "./keys.mjs";

const require = createRequire(new URL("../../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");
const { buildSync } = require("esbuild");

const bundle = buildSync({
  stdin: {
    contents: `
      export { EditorState } from "@codemirror/state";
      export { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from "@codemirror/view";
      export { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
      export { bracketMatching, indentOnInput } from "@codemirror/language";
      export { search, searchKeymap } from "@codemirror/search";
      export { Vim, getCM, vim } from "@replit/codemirror-vim";`,
    resolveDir: resolve(process.argv[2]),
  },
  bundle: true,
  format: "iife",
  globalName: "original",
  minify: true,
  write: false,
}).outputFiles[0].text;

const [seed, count] = [Number(process.argv[3] ?? 1), Number(process.argv[4] ?? 400)];
const cases = process.argv[5]
  ? readFileSync(process.argv[5], "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line))
  : [];
for (let at = 0; at < count; at += 1) cases.push(randomCase(seed + at));

const browser = await chromium.launch({ args: ["--force-device-scale-factor=2"] });
const context = await browser.newContext({ viewport: null });
async function open() {
  const page = await context.newPage();
  page.on("pageerror", (error) => process.stderr.write(`${error}\n`));
  await page.setContent(`<div id="host" style="position: fixed; top: 0; left: 0; width: 600px; height: 208px"></div>`);
  await page.addScriptTag({ content: `(${harness})(${JSON.stringify(bundle)})` });
  return page;
}
let page = await open();
process.stdout.write(`${JSON.stringify(await page.evaluate("letters()"))}\n`);
for (const [at, [text, keys]] of cases.entries()) {
  if (at % 100 === 99) {
    // A page gets slower with each editor that was in it.
    await page.close();
    page = await open();
  }
  const seen = await page.evaluate(([text, keys]) => play(text, keys), [text, split(keys)]);
  process.stdout.write(`${JSON.stringify([text, keys, seen])}\n`);
}
await browser.close();

/** Runs in the page. */
function harness(bundle) {
  const host = document.getElementById("host");
  const load = new Function(`${bundle}; return original`);
  let now, timers, fault, clipboard, reads;
  Date.now = () => now;
  window.setTimeout = (run, wait = 0) => {
    timers.push({ id: (timers.last = (timers.last ?? 0) + 1), run, due: now + wait });
    return timers.last;
  };
  window.clearTimeout = (id) => {
    const at = timers.findIndex((timer) => timer.id === id);
    if (at >= 0) timers.splice(at, 1);
  };
  window.onerror = (message) => {
    fault ??= String(message).replace(/^Uncaught /, "");
    return true;
  };
  window.console.log = () => {};
  Object.defineProperty(navigator, "clipboard", {
    value: {
      readText: () => ({ then: (use) => reads.push(use) }),
      writeText: (text) => {
        clipboard = text;
        return Promise.resolve();
      },
    },
  });
  function wait(time) {
    const end = now + time;
    for (;;) {
      const next = timers.filter((timer) => timer.due <= end).sort((a, b) => a.due - b.due || a.id - b.id)[0];
      if (!next) break;
      timers.splice(timers.indexOf(next), 1);
      now = Math.max(now, next.due);
      next.run();
    }
    now = end;
  }
  function start(text) {
    [now, timers, fault, clipboard, reads] = [1e12, [], null, "", []];
    const original = load();
    const { EditorView } = original;
    const theme = EditorView.theme({
      "&": { height: "100%", fontFamily: "monospace", fontSize: "12px" },
      ".cm-scroller": { overflow: "auto", fontFamily: "monospace", lineHeight: "1.45" },
      ".cm-content": { padding: "16px 0" },
      "&.cm-focused": { outline: "none" },
    });
    const { keymap } = original;
    const view = new EditorView({
      parent: host,
      state: original.EditorState.create({
        doc: text,
        extensions: [
          original.vim(),
          original.search({ literal: true, top: true }),
          keymap.of(original.searchKeymap.filter((binding) => binding.key !== "Mod-f")),
          original.lineNumbers(),
          original.history(),
          original.drawSelection(),
          original.indentOnInput(),
          original.bracketMatching(),
          original.highlightActiveLine(),
          keymap.of([original.indentWithTab, ...original.defaultKeymap, ...original.historyKeymap]),
          theme,
        ],
      }),
    });
    view.focus();
    view.measure();
    return { view, original };
  }
  window.letters = () => {
    const { view } = start("M\tM\u{1f600}é日M\nM");
    const corner = view.contentDOM.getBoundingClientRect();
    const at = (place) => view.coordsAtPos(place);
    const [first, second] = [at(0), at(9)];
    const x = (from, to) => at(to).left - at(from).left;
    const found = {
      left: first.left - corner.left,
      top: first.top - corner.top,
      height: first.bottom - first.top,
      line: second.top - first.top,
      corner: [corner.left, corner.top],
      widths: { M: x(0, 1), "\u{1f600}": x(3, 5), "é": x(5, 6), "日": x(6, 7) },
    };
    view.destroy();
    return found;
  };
  const NAMES = {
    Esc: ["Escape", 27], CR: ["Enter", 13], BS: ["Backspace", 8], Del: ["Delete", 46], Left: ["ArrowLeft", 37],
    Up: ["ArrowUp", 38], Right: ["ArrowRight", 39], Down: ["ArrowDown", 40], Home: ["Home", 36], End: ["End", 35],
    Tab: ["Tab", 9], Ins: ["Insert", 45], PageUp: ["PageUp", 33], PageDown: ["PageDown", 34], Space: [" ", 32], lt: ["<", 188],
  };
  function press(name) {
    let [key, keyCode, held] = [name, name.toUpperCase().charCodeAt(0), ""];
    const parts = /^<((?:[CSAM]-)*)(.+)>$/.exec(name);
    if (parts) {
      held = parts[1];
      [key, keyCode] = NAMES[parts[2]] ?? [parts[2], parts[2].toUpperCase().charCodeAt(0)];
    }
    return {
      key, keyCode, which: keyCode, bubbles: true, cancelable: true,
      ctrlKey: held.includes("C-"), altKey: held.includes("A-"), metaKey: held.includes("M-"),
      shiftKey: held.includes("S-") || /^[A-Z]$/.test(key),
    };
  }
  /** What a browser does with a key in a field. */
  function type(input, { key, ctrlKey }) {
    const { value, selectionStart: from, selectionEnd: to } = input;
    const put = (start, text) => {
      input.value = value.slice(0, start) + text + value.slice(to);
      input.setSelectionRange(start + text.length, start + text.length);
    };
    if (ctrlKey) return;
    if (key.length === 1) put(from, key);
    else if (key === "Backspace") put(from === to ? Math.max(0, from - 1) : from, "");
    else if (key === "ArrowLeft") input.setSelectionRange(Math.max(0, from - 1), Math.max(0, from - 1));
    else if (key === "ArrowRight") input.setSelectionRange(to + 1, to + 1);
  }
  window.play = async (text, keys) => {
    const { view, original } = start(text);
    const { Vim } = original;
    const cm = original.getCM(view);
    const field = () => cm.state.dialog?.querySelector("input");
    const seen = [];
    let last = {};
    // It is what Paseo shows, also after something that Vim could not do.
    let mode = "normal";
    cm.on("vim-mode-change", (change) => (mode = change.mode));
    for (const name of keys) {
      wait(100);
      if (name.startsWith("<wait-")) wait(Number(name.slice(6, -1)));
      else if (name.startsWith("<paste-")) {
        const clipboardData = new DataTransfer();
        clipboardData.setData("text/plain", name.slice(7, -1));
        view.contentDOM.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
      } else if (name.startsWith("<select-")) {
        const [anchor, head] = name.slice(8, -1).split(",").map((at) => Math.min(at, view.state.doc.length));
        view.dispatch({ selection: { anchor, head }, userEvent: "select.pointer" });
      } else {
        const key = press(name);
        const input = field();
        const isLeft = (input ?? view.contentDOM).dispatchEvent(new KeyboardEvent("keydown", key));
        if (isLeft && input) type(input, key);
        else if (isLeft && key.key.length === 1 && !key.ctrlKey && !key.altKey && !key.metaKey) {
          const written = view.state.replaceSelection(key.key);
          view.dispatch(written, { userEvent: "input.type", scrollIntoView: true });
        }
        if (cm.state.vimPlugin.waitForCopy) {
          const clipboardData = new DataTransfer();
          view.contentDOM.dispatchEvent(new ClipboardEvent("copy", { clipboardData, bubbles: true, cancelable: true }));
          clipboard = clipboardData.getData("text/plain") || clipboard;
          await null;
          await null;
        }
        (field() ?? view.contentDOM).dispatchEvent(new KeyboardEvent("keyup", key));
      }
      for (const use of reads.splice(0)) use(clipboard);
      view.measure();
      const { main } = view.state.selection;
      const { vim, dialog } = cm.state;
      const registers = {};
      for (const [name, register] of Object.entries(Vim.getRegisterController().registers)) {
        if (`${register}` !== "") registers[name] = `${register}`;
      }
      const state = {
        text: view.state.doc.toString(),
        selected: [main.anchor, main.head],
        mode,
        status: vim.status ?? "",
        prompt: field()?.value ?? null,
        said: dialog && !field() ? dialog.innerText : null,
        query: cm.state.vimPlugin.query?.spec.search ?? null,
        scroll: [view.scrollDOM.scrollLeft, view.scrollDOM.scrollTop],
        view: view.scrollDOM.clientHeight,
        registers,
        fault,
      };
      fault = null;
      const news = {};
      for (const [name, value] of Object.entries(state)) {
        if (JSON.stringify(value) !== JSON.stringify(last[name])) news[name] = value;
      }
      last = state;
      seen.push(news);
    }
    view.destroy();
    return seen;
  };
}
