// What CodeMirror does in code of each language that Paseo knows, for `tests/syntax.rs`. It uses the copy of the
// languages that parity installs, and another folder with CodeMirror's commands in node_modules:
//
//   npm ci --prefix parity
//   node syntax-original.mjs <the folder> > ../tests/original-syntax.jsonl

import { readdirSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

// All of them have to use the same copies.
const parity = pathToFileURL(resolve(import.meta.dirname, "../../../parity/x.js")).href;
const commands = pathToFileURL(join(resolve(process.argv[2]), "x.js")).href;
const from = (name, parent) => {
  if (name === "@codemirror/commands") return commands;
  return /^@(codemirror|lezer|getpaseo)\//.test(name) && !parent?.includes("/parity/") ? parity : parent;
};
registerHooks({
  resolve: (name, context, next) => next(name, { ...context, parentURL: from(name, context.parentURL) }),
});
const { getLanguageForFile } = await import("@getpaseo/highlight");
const { EditorState } = await import("@codemirror/state");
const { bracketMatching, ensureSyntaxTree, indentOnInput, matchBrackets } = await import("@codemirror/language");
const { indentSelection, insertNewlineAndIndent } = await import("@codemirror/commands");

/** These have rules of their own for how a line is indented, which are not here yet. */
const ONLY_MARKS = ["dart", "groovy", "kt", "lua", "r", "rb", "scala", "sql", "swift"];
const SAMPLES = resolve(import.meta.dirname, "../../../crates/paseo-highlight/tests/samples");
const CASES = 7;

let seed = 20251226;
/** Numbers that are the same each time. */
const random = (below) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return Math.floor((seed / 2 ** 32) * below);
};
const pick = (list) => list[random(list.length)];

/** Some lines of a file, sometimes with a mistake in them. */
function part(code) {
  const lines = code.split("\n");
  const start = random(3) ? random(lines.length) : 0;
  let text = lines.slice(start, start + 1 + random(14)).join("\n");
  for (let left = random(3); left > 0; left -= 1) {
    const at = random(text.length + 1);
    const added = pick(["", "", "(", ")", "{", "}", "[", "]", "()", "{}", "[]", "\n", "\t", "  "]);
    text = text.slice(0, at) + added + text.slice(at + (added ? 0 : 1));
  }
  return text.isWellFormed() ? text : part(code);
}

/** Places beside brackets and at both ends of lines matter more than others. */
function places(text) {
  const near = [...text.matchAll(/[()[\]{}]|$/gm)].flatMap(({ index }) => [index, Math.min(index + 1, text.length)]);
  const starts = [...text.matchAll(/^[ \t]*/gm)].map(({ index, 0: spaces }) => index + spaces.length);
  const pairs = [...text.matchAll(/\(\)|\[\]|\{\}/g)].map(({ index }) => index + 1);
  const picked = [pick(near), pick(near), pick(starts), pick(pairs.length ? pairs : near), random(text.length + 1)];
  return picked.filter((place) => text.slice(0, place).isWellFormed());
}

const change = (before, transaction) => {
  const changes = [];
  transaction.changes.iterChanges((from, to, _start, _end, added) => changes.push([from, to, added.toString()]));
  return [changes, transaction.newSelection.main.head];
};

/** What Vim's keys ask: what the place is part of, what the brackets beside it go with, and the element around it. */
function asked(state, place) {
  const tree = ensureSyntaxTree(state, place);
  const part = /comment|string/i.exec(tree?.resolve(place).type.name ?? "")?.[0].toLowerCase() ?? null;
  const other = (direction) => {
    const end = matchBrackets(state, place, direction)?.end;
    return end ? [end.from, end.to] : null;
  };
  let node = tree?.resolve(state.sliceDoc(place, place + 1) === "<" ? place + 1 : place);
  while (node && !(node.firstChild?.type.name === "OpenTag" && node.lastChild.type.name === "CloseTag")) node = node.parent;
  const tags = node && [node.firstChild, node.lastChild].map(({ from, to }) => [from, to]);
  return [part, other(-1), other(1), tags ?? null];
}

/** Selects from a place on, over some lines. */
function farther(text, place) {
  const to = Math.min(place + 60, text.length);
  return text.slice(0, to).isWellFormed() ? to : to - 1;
}

const [marks] = bracketMatching().flat(9).filter((extension) => extension.create);
const files = readdirSync(SAMPLES).map((name) => [name, readFileSync(join(SAMPLES, name), "utf8")]);
files.push(["sample.txt", files.find(([name]) => name.endsWith(".ts"))[1]]);
for (const [name, code] of files) {
  const language = getLanguageForFile(name);
  for (let count = 0; count < CASES; count += 1) {
    const text = part(code);
    for (const place of places(text)) {
      const stateWith = (doc, at) => {
        const state = EditorState.create({ doc, selection: { anchor: at }, extensions: [language ?? [], indentOnInput()] });
        if (language) ensureSyntaxTree(state, doc.length, 60_000);
        return state;
      };
      const state = stateWith(text, place);
      const plugin = marks.create({ state });
      const marked = [];
      plugin.decorations.between(0, text.length, (from, to, { spec }) => {
        marked.push([from, to, spec.class === "cm-matchingBracket"]);
      });
      let entered = null;
      let typed = null;
      let indented = null;
      if (!ONLY_MARKS.some((extension) => name.endsWith(`.${extension}`))) {
        insertNewlineAndIndent({ state, dispatch: (transaction) => (entered = change(state, transaction)) });
        const head = farther(text, place);
        const selected = state.update({ selection: { anchor: place, head } }).state;
        indented = [head, null];
        indentSelection({ state: selected, dispatch: (transaction) => (indented[1] = change(selected, transaction)) });
        const letter = pick(["}", ")", "]", "n", "e", ":"]);
        const after = state.update({ ...state.replaceSelection(letter), userEvent: "input.type" });
        typed = [letter, after.newDoc.toString() === text.slice(0, place) + letter + text.slice(place) ? null : change(state, after)];
      }
      process.stdout.write(`${JSON.stringify([name, text, place, marked, entered, typed, asked(state, place), indented])}\n`);
    }
  }
}
