// Sends random output through the original terminal and through the port, and shows the shortest
// output that makes a difference.
//
//   cargo build --release -p paseo-screen --example outcomes
//   node crates/paseo-screen/compare/fuzz.mjs [seed] [cases per group] [group]

import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { GROUPS, random, randomCase } from "./cases.mjs";
import { run } from "./original.mjs";

const PROGRAM = path.resolve(import.meta.dirname, "../../../target/release/examples/outcomes");
const [seed = "1", count = "300", only] = process.argv.slice(2);
const folder = mkdtempSync(path.join(tmpdir(), "paseo-screen-"));

function port(cases) {
  const file = path.join(folder, "cases.json");
  writeFileSync(file, JSON.stringify(cases));
  const { status, stdout, stderr } = spawnSync(PROGRAM, [file], { encoding: "utf8", maxBuffer: 2 ** 30 });
  if (status !== 0) throw new Error(stderr || "Build the example first.");
  return JSON.parse(stdout);
}

const same = (one, other) => one.output === other.output && JSON.stringify(one.lines) === JSON.stringify(other.lines);

async function differs(steps, sizes) {
  const test = { ...sizes, steps };
  try {
    return !same(await run(test), port([test])[0]);
  } catch {
    return true;
  }
}

/** Leaves out every step that is not needed for the difference. */
async function shorten({ steps, ...sizes }) {
  let left = steps;
  for (let index = 0; index < left.length; ) {
    const fewer = left.toSpliced(index, 1);
    if (await differs(fewer, sizes)) left = fewer;
    else index += 1;
  }
  return { ...sizes, steps: left };
}

try {
  for (const [group, kinds] of Object.entries(GROUPS)) {
    if (only && only !== group) continue;
    const below = random(Number(seed));
    const cases = Array.from({ length: Number(count) }, () => randomCase(below, kinds));
    const ours = port(cases);
    const different = [];
    for (const [index, test] of cases.entries()) {
      if (!same(await run(test), ours[index])) different.push(test);
    }
    console.log(`${group}: ${cases.length - different.length} of ${cases.length} the same`);
    different.sort((one, other) => one.steps.length - other.steps.length);
    const shown = new Set();
    for (const test of different.slice(0, 12)) {
      const short = await shorten(test);
      const shape = JSON.stringify(short.steps).replaceAll(/\d+|[a-z ]{3,}/gi, "");
      if (shown.has(shape) || shown.size === 5) continue;
      shown.add(shape);
      const [theirs, [our]] = [await run(short), port([short])];
      console.log(`  ${JSON.stringify(short)}`);
      console.log(`    original ${JSON.stringify(theirs.output).slice(0, 300)}`);
      console.log(`    port     ${JSON.stringify(our.output).slice(0, 300)}`);
    }
  }
} finally {
  rmSync(folder, { recursive: true });
}
