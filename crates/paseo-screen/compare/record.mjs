// Records what the original terminal does with random output, for the tests of this crate:
//
//   npm ci --prefix parity
//   node crates/paseo-screen/compare/record.mjs

import { writeFileSync } from "node:fs";
import path from "node:path";
import { GROUPS, random, randomCase } from "./cases.mjs";
import { VERSION, run } from "./original.mjs";

const PER_GROUP = 12;
// These two mix in what is known to differ. `rio.rs` lists it.
const { tabs, everything, ...groups } = GROUPS;

const cases = [];
for (const [group, kinds] of Object.entries(groups)) {
  const below = random(1);
  for (let index = 0; index < PER_GROUP; index += 1) {
    const test = randomCase(below, kinds);
    const { output, lines } = await run(test);
    cases.push(JSON.stringify({ group, ...test, output, lines }));
  }
}
const file = path.resolve(import.meta.dirname, "../tests/original.json");
writeFileSync(file, `{"version":"${VERSION}","cases":[\n${cases.join(",\n")}\n]}\n`);
