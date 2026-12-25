// What the keys of CodeMirror do with random texts, for `tests/writing.rs`.
//
// node writing-original.mjs <a folder with CodeMirror's packages in node_modules> > ../tests/original-writing.jsonl

import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const require = createRequire(join(resolve(process.argv[2]), "x.js"));
const { EditorState, EditorSelection } = require("@codemirror/state");
const { EditorView } = require("@codemirror/view");
const commands = require("@codemirror/commands");

let seed = 20251225;
/** Numbers that are the same each time. */
const random = (below) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return Math.floor((seed / 2 ** 32) * below);
};
const pick = (list) => list[random(list.length)];

const PIECES = [
  " ", " ", "  ", "    ", "\t", "\n", "\n", "\n\n", "a", "word", "zwei", "_x1", ".", "(", ")", "{", "}", "::", "->", "é", "e\u0301",
  "😀", "👩‍👧", "日本", "。", "🇫🇷", "\n  ", "\n    ", "3", ",",
];

/** It has no page, so it only knows about the text. */
const viewOf = (state) =>
  Object.create(EditorView.prototype, {
    state: { value: state },
    textDirectionAt: { value: () => 0 },
    viewport: { value: { from: 0, to: state.doc.length } },
    bidiCache: { value: [] },
  });

const selected = (selection) => [selection.main.anchor, selection.main.head];

const cases = {
  wordLeft: (view) => view.moveByGroup(view.state.selection.main, false).head,
  wordRight: (view) => view.moveByGroup(view.state.selection.main, true).head,
  letterLeft: (view) => view.moveByChar(view.state.selection.main, false).head,
  letterRight: (view) => view.moveByChar(view.state.selection.main, true).head,
};
for (const name of [
  "deleteCharBackward", "deleteCharForward", "deleteGroupBackward", "deleteGroupForward", "insertNewlineAndIndent",
  "insertBlankLine", "indentMore", "indentLess", "moveLineUp", "moveLineDown", "copyLineUp", "copyLineDown", "splitLine",
  "transposeChars", "selectLine",
]) {
  cases[name] = ({ state }) => {
    let after = null;
    commands[name]({ state, dispatch: (change) => (after = change.state) });
    return after && [after.doc.toString(), ...selected(after.selection)];
  };
}

for (const name of Object.keys(cases)) {
  for (let count = 0; count < 120; count += 1) {
    let text = "";
    for (let left = random(14); left > 0; left -= 1) text += pick(PIECES);
    // Brackets around the caret have a rule of their own, which is not here yet.
    if (name === "insertNewlineAndIndent") text = text.replace(/[(){}]/g, "");
    const letters = [...new Intl.Segmenter().segment(text)].map((letter) => letter.index);
    letters.push(text.length);
    const head = pick(letters);
    const anchor = random(3) === 0 && !name.startsWith("word") && !name.startsWith("letter") ? pick(letters) : head;
    const selection = EditorSelection.single(anchor, head);
    const state = EditorState.create({ doc: text, selection });
    process.stdout.write(`${JSON.stringify([name, text, anchor, head, cases[name](viewOf(state))])}\n`);
  }
}
