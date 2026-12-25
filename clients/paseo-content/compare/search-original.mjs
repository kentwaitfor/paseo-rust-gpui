// What CodeMirror finds and replaces in random texts, for `tests/search.rs`.
//
// node search-original.mjs <a folder with CodeMirror's packages in node_modules> > ../tests/original-search.jsonl

import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const require = createRequire(join(resolve(process.argv[2]), "x.js"));
const { EditorState, EditorSelection } = require("@codemirror/state");
const search = require("@codemirror/search");

let seed = 20251225;
/** Numbers that are the same each time. */
const random = (below) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return Math.floor((seed / 2 ** 32) * below);
};
const pick = (list) => list[random(list.length)];

const PIECES = ["a", "a", "A", "b", "ab", " ", "\n", "e", "é", "e\u0301", "É", "ß", "ſ", "ﬁ", "f", "i", "İ", "Σ", "σ", "ς", "😀", "½", "1", "한", "日", "𐐀", "𐐨"];
const text = (most) => Array.from({ length: random(most) + 1 }, () => pick(PIECES)).join("");

const commands = {
  next: search.findNext,
  previous: search.findPrevious,
  replace: search.replaceNext,
  replaceAll: search.replaceAll,
};

for (let count = 0; count < 3000; count += 1) {
  const doc = text(18);
  let wanted = text(random(3) + 1).replaceAll("\n", "");
  if (random(3) === 0) wanted = doc.slice(random(doc.length)).split("\n")[0].slice(0, 3);
  // Half of a letter can't be written in the field.
  if (!wanted || !wanted.isWellFormed()) continue;
  const query = new search.SearchQuery({ search: wanted, replace: pick(["", "x", "aa", wanted]), literal: true });
  const places = [...[...doc].reduce((all, letter) => [...all, all.at(-1) + letter.length], [0])];
  const matches = [];
  const start = EditorState.create({ doc });
  const cursor = query.getCursor(start);
  while (!cursor.next().done) matches.push([cursor.value.from, cursor.value.to, cursor.value.precise]);
  // Mostly the selection is where a search left it.
  const at = pick(places);
  let [anchor, head] = random(3) === 0 ? [at, pick(places)] : [at, at];
  if (matches.length && random(2) === 0) [anchor, head] = pick(matches);
  const name = pick(Object.keys(commands));
  let state = EditorState.create({ doc, selection: EditorSelection.single(anchor, head), extensions: search.search({ literal: true }) });
  state = state.update({ effects: search.setSearchQuery.of(query) }).state;
  const before = state;
  const view = {
    get state() {
      return state;
    },
    root: { activeElement: null },
    dispatch: (change) => (state = state.update(change).state),
  };
  // Without a page there is no panel that could be asked for its field.
  const done = commands[name](Object.assign(Object.create(require("@codemirror/view").EditorView.prototype, {
    state: { get: () => state },
    root: { value: { activeElement: null } },
    dispatch: { value: view.dispatch },
    plugin: { value: () => null },
  })));
  const { main } = state.selection;
  const after = done && state !== before ? [state.doc.toString(), main.anchor, main.head] : null;
  process.stdout.write(`${JSON.stringify([doc, query.search, query.replace, matches, anchor, head, name, after])}\n`);
}
