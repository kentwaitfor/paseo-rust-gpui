// What CodeMirror's keys for comments do in code of each language that Paseo knows, for `tests/comments.rs`. It uses the
// copy of the languages that parity installs, and another folder with CodeMirror's commands in node_modules:
//
//   npm ci --prefix parity
//   node comments-original.mjs <the folder> > ../tests/original-comments.jsonl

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
const { ensureSyntaxTree } = await import("@codemirror/language");
const { toggleBlockComment, toggleComment } = await import("@codemirror/commands");

const SAMPLES = resolve(import.meta.dirname, "../../../crates/paseo-highlight/tests/samples");

let seed = 20251227;
/** Numbers that are the same each time. */
const random = (below) => {
  seed = (Math.imul(seed, 1103515245) + 12345) >>> 0;
  return Math.floor((seed / 2 ** 32) * below);
};
const pick = (list) => list[random(list.length)];

const FEW = `const shown = (
  <main id="a">
    text
    <b>one</b> two
    <ul
      className="x"
    >
      {rows.map((row) => <li key={row}>{row}</li>)}

      <li>
        last
      </li>
    </ul>
    {shown}
    <></>
  </main>
);
`;
const PAGE = `<main>
  <p>one</p>
  <script>
    let a = 1;
  </script>
  <style>
    p { color: red }
  </style>
  <textarea>
    text
  </textarea>
</main>
`;
const files = readdirSync(SAMPLES).map((name) => [name, readFileSync(join(SAMPLES, name), "utf8")]);
files.push(["sample.txt", "one\n  two\n"], ["few.jsx", FEW], ["few.tsx", FEW], ["few.html", PAGE], ["few.svelte", PAGE]);

/** Some lines of a file. */
function part(code) {
  const lines = code.split("\n");
  const start = random(3) ? random(lines.length) : 0;
  return lines.slice(start, start + 1 + random(12)).join("\n");
}

const place = (text) => {
  for (;;) {
    const line = pick([...text.matchAll(/^[ \t]*/gm)]);
    const at = pick([line.index, line.index + line[0].length, random(text.length + 1)]);
    if (text.slice(0, at).isWellFormed()) return at;
  }
};

for (const [name, code] of files) {
  const language = getLanguageForFile(name);
  for (let count = 0; count < (name.startsWith("few") ? 40 : 12); count += 1) {
    const text = name.startsWith("few") && random(3) ? code : part(code);
    if (!text.isWellFormed()) continue;
    const anchor = place(text);
    const head = random(2) ? place(text) : anchor;
    for (const [key, command] of Object.entries({ lines: toggleComment, block: toggleBlockComment })) {
      const seen = [];
      let state = EditorState.create({ doc: text, selection: { anchor, head }, extensions: [language ?? []] });
      // Again and again, because the second time often takes back the first.
      for (let times = 0; times < 3; times += 1) {
        if (language) ensureSyntaxTree(state, state.doc.length, 60_000);
        let after = null;
        command({ state, dispatch: (transaction) => (after = transaction.state) });
        if (!after) break;
        state = after;
        const { main } = state.selection;
        const doc = state.doc.toString();
        let start = 0;
        while (start < Math.min(doc.length, text.length) && doc[start] === text[start]) start += 1;
        let end = 0;
        while (end < Math.min(doc.length, text.length) - start && doc.at(-1 - end) === text.at(-1 - end)) end += 1;
        // What is in the place of a part of the first text.
        seen.push([start, end, doc.slice(start, doc.length - end), main.anchor, main.head]);
      }
      process.stdout.write(`${JSON.stringify([name, text, anchor, head, key, seen])}\n`);
    }
  }
}
