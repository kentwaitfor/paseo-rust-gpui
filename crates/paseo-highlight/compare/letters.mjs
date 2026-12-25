// Writes which characters can be in names, as JavaScript's regular expressions know them.
//
//   node crates/paseo-highlight/compare/letters.mjs

import { writeFileSync } from "node:fs";
import path from "node:path";

/** Each set has a bit of its own, in this order. `languages/letters/mod.rs` gives them names. */
const SETS = [/\p{ID_Start}/u, /\p{ID_Continue}/u, /[\p{Ll}\p{Lm}\p{Lo}\p{Nl}\u1885\u1886\u2118\u212E\u309B\u309C]/u, /[\p{L}\p{N}]/u, /[\p{S}\p{P}]/u];

const changes = [];
let before = -1;
for (let code = 0; code <= 0x10ffff; code++) {
  const text = String.fromCodePoint(code);
  const sets = SETS.reduce((bits, set, index) => bits | (set.test(text) ? 1 << index : 0), 0);
  if (sets !== before) changes.push((code << SETS.length) | sets);
  before = sets;
}
const lines = [];
for (let at = 0; at < changes.length; at += 12) {
  lines.push(`    ${changes.slice(at, at + 12).map((change) => `0x${change.toString(16)},`).join(" ")}\n`);
}
const body = `//! Written by \`compare/letters.mjs\` from Unicode ${process.versions.unicode}. Don't edit it.

/// Where the sets that a character is in change. The lowest ${SETS.length} bits are the sets from there on.
pub static CHANGES: [u32; ${changes.length}] = [
${lines.join("")}];
`;
writeFileSync(path.resolve(import.meta.dirname, "../src/languages/letters/table.rs"), body);
