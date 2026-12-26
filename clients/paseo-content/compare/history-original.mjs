// What CodeMirror undoes and selects again after random keys, for `tests/history.rs`.
//
// node history-original.mjs <a folder with CodeMirror's packages in node_modules> > ../tests/original-history.jsonl

import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const require = createRequire(join(resolve(process.argv[2]), "x.js"));
const { EditorSelection, EditorState, Transaction } = require("@codemirror/state");
const { history, redo, redoSelection, undo, undoSelection } = require("@codemirror/commands");

let seed = 20251229;
/** Numbers that are the same each time. */
const random = (below) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return Math.floor((seed / 2 ** 32) * below);
};
const pick = (list) => list[random(list.length)];

const BACK = { undo, redo, undoSelection, redoSelection };
const WAYS = { keys: "select", mouse: "select.pointer", search: "select.search", other: undefined };

/** Presses so many of these keys, and then so many of others. */
function record(...parts) {
  const text = "one two three";
  let state = EditorState.create({ doc: text, extensions: history() });
  let time = 1_000_000;
  const steps = [];
  const names = parts.flatMap(([count, names]) => Array.from({ length: count }, () => pick(names)));
  for (const name of names) {
    time += pick([0, 50, 200, 499, 500, 900]);
    const before = state.doc.toString();
    const { main } = state.selection;
    const annotations = Transaction.time.of(time);
    const step = [time, name];
    if (BACK[name]) {
      BACK[name]({ state, dispatch: (transaction) => (state = transaction.state) });
    } else if (name === "select") {
      const way = pick(Object.keys(WAYS));
      const anchor = random(4) ? random(before.length + 1) : main.anchor;
      const head = random(3) ? anchor : random(before.length + 1);
      step.push(way, anchor, head);
      const selection = EditorSelection.single(anchor, head);
      state = state.update({ selection, userEvent: WAYS[way], annotations }).state;
    } else if (name === "erase") {
      const from = main.empty ? Math.max(0, main.head - 1) : main.from;
      if (from === main.to) continue;
      const changes = { from, to: main.to };
      state = state.update({ changes, userEvent: "delete.backward", annotations }).state;
    } else {
      const added = pick(["a", "b", "cd"]);
      step.push(added);
      const change = state.replaceSelection(added);
      state = state.update({ ...change, userEvent: name === "type" ? "input.type" : "input", annotations }).state;
    }
    const after = state.doc.toString();
    const now = [state.selection.main.anchor, state.selection.main.head];
    steps.push([...step, after === before ? now : [...now, after]]);
  }
  process.stdout.write(`${JSON.stringify([text, steps])}\n`);
}

const FEW = ["type", "type", "erase", "paste", "select", "select"];
const ALL = [...FEW, ...Object.keys(BACK), "undoSelection", "undoSelection"];
for (let count = 0; count < 200; count += 1) record([40, ALL]);
// More than what is kept.
record([400, ["paste", "erase"]], [200, ["undo"]], [200, ["redo"]]);
record([260, ["select"]], [260, ["undoSelection"]], [260, ["redoSelection"]]);
record([400, ["paste", "erase", "select"]], [300, ["undoSelection"]], [300, ["redoSelection"]]);
