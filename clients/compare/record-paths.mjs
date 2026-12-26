// Writes down which paths the terminals of the original app find in random output, for the tests of
// paseo-terminal. That code is in no package, so this needs a clone of https://github.com/getpaseo/paseo at the tag
// v0.22.4, and `npm ci` in parity. No window opens.
//
//   node record-paths.mjs <clone> <file> [--stories 60] [--seed 1]
//
// The Rust side reads it with
//   PASEO_PATHS=<file> cargo test -p paseo-terminal --test paths -- --ignored

import { readFileSync, writeFileSync } from "node:fs";
import { createRequire, stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals: [clone, file], values } = parseArgs({ allowPositionals: true, options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } } });
const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");

const chance = randomFrom(Number(values.seed));
const random = (below) => Math.floor(chance() * below);
const pick = (list) => list[random(list.length)];

const E = "\x1b";
const paths = ["src/main.rs", "./a.ts", "../b/c.tsx", "/etc/hosts", "~/notes.md", "main.rs", "Makefile", "a b/c d.txt", "C:\\a\\b.ts", "\\\\?\\C:\\x", "file:///etc/hosts", "https://a.example/x.ts", "a/b/", "--- a/src/x.rs", "+++ b/src/x.rs", "diff --git a/x.rs b/y.rs", "日本/中文.md", "a/👍.txt", "/", "//x", ".", "..", "a.b.c", "$HOME/x", "node_modules/@x/y/index.js", "x".repeat(40) + "/y.rs"];
const ends = ["", "", "", ":1", ":12:3", ":12:3-14", ":12:3-14:5", ":0", "(7)", "(7,8)", "(7, 8)", "[7]", "[7, 8]", ", line 7", ", line 7, column 8", " line 7", ":line 7", " on line 7", " on line 7, column 8", '", line 7', "', line 7, col 8", " (7:8)", " 7:8", "#7", "#L7", "#L7-L9", ".", ",", ")", "]", "'", '"', "`", ";", "...", ": error", "\u00a0(7)"];
const pieces = ["word", "(", ")", "[", "]", "<", ">", '"', "'", "`", ",", ".", ":", " ", " ", "  ", "\t", "|", "=", "中", "👍", "e\u0301", "\r\n", "\r\n", `${E}[3C`, `${E}[31m`, `${E}[K`];
const located = () => pick(["", "", "", '"', "'", "(", "[", "in "]) + pick(paths) + pick(ends);
const output = () => Array.from({ length: 3 + random(25) }, () => (random(2) ? located() : pick(pieces))).join("");
const stories = Array.from({ length: Number(values.stories) }, () => ({ size: [4 + random(60), 3 + random(8)], output: output() }));
// Longer than it looks, a longer path than it takes, and more links than it takes.
if (values.stories > 20) {
  stories[0] = { size: [50, 60], output: `a/b.rs ${"x ".repeat(1100)} a/c.rs` };
  stories[1] = { size: [50, 60], output: `${"a/".repeat(260)}b.rs c/d.rs` };
  stories[2] = { size: [50, 9], output: Array.from({ length: 30 }, (_, at) => `d/${at}.rs`).join(" ") };
}

const links = path.join(path.resolve(clone), "packages/app/src/terminal/local-links");
const [parsing, provider] = ["parsing", "provider"].map((name) => {
  const code = readFileSync(path.join(links, `terminal-local-link-${name}.ts`), "utf8");
  return stripTypeScriptTypes(code, { mode: "transform" }).replace(/^import[^;]*;$/gm, "").replace(/^export /gm, "");
});

const browser = await chromium.launch();
const lines = [];
try {
  const page = await browser.newPage();
  await page.setContent("<body><div id=at></div>");
  for (const name of ["@xterm/xterm", "@xterm/addon-unicode-graphemes"]) await page.addScriptTag({ path: require.resolve(name) });
  await page.addScriptTag({ content: `globalThis.newProvider = (() => { ${parsing}\n${provider}\nreturn createTerminalLocalFileLinkProvider; })();` });
  for (const story of stories) lines.push(JSON.stringify({ ...story, links: await page.evaluate(find, story) }));
} finally {
  await browser.close();
}
writeFileSync(file, lines.join("\n") + "\n");
const rows = lines.reduce((sum, line) => sum + JSON.parse(line).links.length, 0);
console.log(`${lines.length} outputs with paths in ${rows} rows in ${file}`);

/** Runs in the page. */
async function find({ size: [cols, rows], output }) {
  const terminal = new Terminal({ cols, rows, allowProposedApi: true, scrollback: 1000 });
  terminal.loadAddon(new UnicodeGraphemesAddon.UnicodeGraphemesAddon());
  terminal.unicode.activeVersion = "15-graphemes";
  terminal.open(document.getElementById("at"));
  await new Promise((done) => terminal.write(output, done));
  // The test says the same of which paths lead somewhere.
  const resolveLink = async ({ text }) => (text.length % 4 === 0 ? null : {});
  const provider = newProvider(terminal, { resolveLink, openLink() {} });
  const found = [];
  for (let y = 1; y <= terminal.buffer.active.length; y++) {
    const links = await new Promise((done) => provider.provideLinks(y, done));
    if (links) found.push({ row: y - 1, links: links.map(({ text, range: { start, end } }) => ({ text, start: [start.y - 1, start.x - 1], end: [end.y - 1, end.x] })) });
  }
  terminal.dispose();
  return found;
}
