// Collects Lucide's icons from the web app of Paseo 0.22.4, so that they are the same ones.
//
//   node tools/icons.mjs [folder of @getpaseo/server]

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import vm from "node:vm";

const here = path.join(import.meta.dirname, "..");
const server = process.argv[2] ?? path.join(here, "../../parity/node_modules/@getpaseo/server");
const scripts = path.join(server, "dist/server/web-ui/_expo/static/js/web");
// The app keeps the ones it uses itself apart from the others.
const files = readdirSync(scripts).filter((name) => name.endsWith(".js"));
const text = files.map((name) => readFileSync(path.join(scripts, name), "utf8")).join("\n");
const icons = {};
const pascal = (name) => name.replace(/(^|-)([a-z0-9])/g, (_, _dash, letter) => letter.toUpperCase());
for (const [, name, node, aliases = "[]"] of text.matchAll(/\{name:"([a-z0-9-]+)",size:24,node:(\[\[.*?\]\])(?:,aliases:(\[.*?\]))?\}/g)) {
  // Only data: a list of shapes.
  const shapes = vm.runInNewContext(node, Object.create(null));
  const parts = shapes.map(([shape, { key, ...attributes }]) =>
    `<${shape} ${Object.entries(attributes).map(([key, value]) => `${key}="${value}"`).join(" ")}/>`);
  for (const each of [name, ...JSON.parse(aliases)]) icons[pascal(each)] = parts.join("");
}
mkdirSync(path.join(here, "js/dist"), { recursive: true });
const written = JSON.stringify(icons);
writeFileSync(path.join(here, "js/dist/icons.json"), written);
console.log(`${Object.keys(icons).length} icons, ${Math.round(written.length / 1024)} KB`);
