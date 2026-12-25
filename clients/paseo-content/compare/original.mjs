// Paseo's own reader of markdown, from a checkout of Paseo 0.22.4.

import { readFileSync } from "node:fs";
import path from "node:path";

const READER = "packages/react-native-enriched-markdown/src/web/wasm/md4c.js";

/** Its tree in the form of `tests/common`: kind, attributes, text and children, without what follows from the rest. */
export function short({ type, attributes = {}, content, children = [] }) {
  const { fenceChar, headRowCount, bodyRowCount, ...kept } = attributes;
  if (fenceChar) kept.fenced = "true";
  const names = Object.keys(kept).sort();
  return [
    type,
    ...(names.length ? [Object.fromEntries(names.map((name) => [name, kept[name]]))] : []),
    ...(content === undefined ? [] : [content]),
    ...(children.length ? [children.map(short)] : []),
  ];
}

export async function originalReader(checkout, form = short) {
  const source = readFileSync(path.join(checkout, READER), "utf8").replace(/export default \w+;?\s*$/, "");
  const module = { exports: {} };
  globalThis.window ??= globalThis;
  new Function("module", "exports", source)(module, module.exports);
  const reader = await (module.exports.default ?? module.exports)();
  const parse = reader.cwrap("parseMarkdown", "string", ["string", ...Array(8).fill("number")]);
  // The flags of `parseMarkdownSync`: maths and admonitions are on.
  return (text, breaks) => form(JSON.parse(parse(text, 0, 1, 0, 0, 0, breaks === "hard" ? 1 : 0, 0, 1)));
}
