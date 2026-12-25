// Asks xterm.js, as Paseo sets it up, which links to web pages it finds in random output, and writes
// them down. Needs `npm ci` in parity. No window opens.
//
//   node record-links.mjs <file> [--stories 60] [--seed 1]
//
// The Rust side reads it with
//   PASEO_LINKS=<file> cargo test -p paseo-terminal --test links -- --ignored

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
const marked = (address, text, id = "") => `${E}]8;${id};${address}${E}\\${text}${E}]8;;${E}\\`;
const addresses = ["https://paseo.sh", "http://127.0.0.1:3000/", "https://paseo.sh/docs?a=1&b=[2]#top", "HTTPS://PASEO.SH/A", "HttP://no.example", "https://", "https://x", "http://user@a.example/~me", "http://user:word@a.example:8080/x*", "https://a.example:443/x", "https://a.example/a,b.", "https://例え.jp/あ", "https://a.example/中文/ü/👍", "http://[::1]:80/a", "https://a.example/https://b.example", "https:///three", "http://1.2/x", "https://a_b.example/%zz", "https://a.example/-----------------------------------------"];
const pieces = [...addresses, ...addresses, "word", "a", "(", ")", "<", ">", '"', "'", "*", "!", ",", ".", " ", " ", "  ", "\t", "中", "👍", "e\u0301", "\u00a0", "\ufeff", "https", "://", "\r\n", "\r\n", `${E}[3C`, `${E}[31m`, `${E}[K`];
let count = 0;
// The port takes neighbors with the same address for one link, so each one here has its own.
const address = () => `${pick([...addresses, "file:///etc", "mailto:a@b.example", "no address"])}#${++count}`;
const marks = () => marked(address(), pick(["here", "a longer text for a link", "中文", "https://other.example/x", "a\r\nb", "x y"]), pick(["", "", "id=1"]));
const output = () => Array.from({ length: 3 + random(25) }, () => (random(5) === 0 ? marks() : pick(pieces))).join("");
const stories = Array.from({ length: Number(values.stories) }, () => ({ size: [4 + random(30), 3 + random(8)], output: output() }));
// Longer than it looks.
if (values.stories > 20) stories[0] = { size: [40, 60], output: `https://a.example/${"x".repeat(4500)} https://paseo.sh` };

/** The add-on is only in the bundle of the web app. */
function webLinks() {
  const folder = path.join(originalDaemon().cwd, "dist/server/web-ui/_expo/static/js/web");
  const name = readdirSync(folder).find((name) => /^terminal-pane-.*\.js$/.test(name));
  const modules = readFileSync(path.join(folder, name), "utf8").split(/^(?=__d\()/m);
  return modules.find((code) => code.includes('"WebLinksAddon"'));
}

const browser = await chromium.launch();
let lines = [];
try {
  const page = await browser.newPage();
  await page.setContent("<body><div id=at></div>");
  for (const name of ["@xterm/xterm", "@xterm/addon-unicode-graphemes"]) await page.addScriptTag({ path: require.resolve(name) });
  await page.addScriptTag({ content: `globalThis.webLinks = {}; const __d = (define) => define(globalThis, null, null, null, null, webLinks); ${webLinks()}` });
  for (const story of stories) lines.push(JSON.stringify({ ...story, links: await page.evaluate(find, story) }));
} finally {
  await browser.close();
}
writeFileSync(file, lines.join("\n") + "\n");
const rows = lines.reduce((sum, line) => sum + JSON.parse(line).links.length, 0);
console.log(`${lines.length} outputs with links in ${rows} rows in ${file}`);

/** Runs in the page. */
async function find({ size: [cols, rows], output }) {
  const terminal = new Terminal({ cols, rows, allowProposedApi: true, scrollback: 1000, linkHandler: { activate() {} } });
  terminal.loadAddon(new UnicodeGraphemesAddon.UnicodeGraphemesAddon());
  terminal.unicode.activeVersion = "15-graphemes";
  terminal.loadAddon(new webLinks.WebLinksAddon(() => {}));
  terminal.open(document.getElementById("at"));
  await new Promise((done) => terminal.write(output, done));
  const { linkProviders } = terminal._core._linkProviderService;
  const found = [];
  for (let y = 1; y <= terminal.buffer.active.length; y++) {
    const links = [];
    for (const provider of linkProviders) provider.provideLinks(y, (some) => links.push(...(some ?? [])));
    const at = (link, x) => {
      const place = (one) => one.y * cols + one.x;
      return place(link.range.start) <= y * cols + x && y * cols + x <= place(link.range.end);
    };
    // The link on each cell. The first one counts.
    const cells = Array.from({ length: cols }, (_, x) => links.findIndex((link) => at(link, x + 1)));
    if (links.length > 0) found.push({ row: y - 1, cells, links: links.map(({ text, range: { start, end } }) => ({ text, start: [start.y - 1, start.x - 1], end: [end.y - 1, end.x] })) });
  }
  terminal.dispose();
  return found;
}
