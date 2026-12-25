// Prepares markdown with Paseo's own code and with this crate, step by step, and shows where the results differ.
//
//   cargo build --release --manifest-path clients/Cargo.toml -p paseo-content --example prepare
//   node clients/paseo-content/compare/preparation.mjs --paseo CHECKOUT [--packages FOLDER] [--steps math,html]
//     [--random 5000] [--seed 1] [--show 5] [--cut 12000] [FILE...]
//
// `CHECKOUT` is a copy of Paseo's repository at 0.22.4 whose packages are installed, or `--packages` is a folder with
// them. A few are known to differ: odd spellings of `file:` addresses, because Rust's library reads them otherwise than
// a browser does, and one page of changes in a few hundred. There the port remembers more of what it measured in a file
// that was closed, and does not take half a character for a place in a text.

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { originalPreparation } from "./preparation-original.mjs";
import { randomOptions, randomText, STEPS } from "./preparation-random.mjs";
import { randomNumbers } from "./random.mjs";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    paseo: { type: "string" },
    packages: { type: "string" },
    steps: { type: "string", default: STEPS.join(",") },
    random: { type: "string", default: "0" },
    seed: { type: "string", default: "1" },
    show: { type: "string", default: "5" },
    cut: { type: "string", default: "Infinity" },
  },
});
const program = path.resolve(import.meta.dirname, "../../target/release/examples/prepare");
const original = await originalPreparation(values.paseo, values.packages);
const files = positionals
  .map((file) => [...readFileSync(file, "utf8").replace(/^\ufeff/, "")].slice(0, Number(values.cut)).join(""))
  .filter((text) => text.isWellFormed());

let anyDiffers = false;
for (const step of values.steps.split(",")) {
  const random = randomNumbers(Number(values.seed));
  const cases = [
    ...Array.from({ length: Number(values.random) }, () => [step, randomOptions(step, random), randomText(step, random)]),
    ...files.map((text) => [step, randomOptions(step, random), text]),
  ];
  let started = performance.now();
  const expected = cases.map((one) => original(one));
  const originalTime = performance.now() - started;
  started = performance.now();
  const { stdout, stderr, status } = spawnSync(program, {
    input: cases.map((one) => JSON.stringify(one)).join("\n"),
    encoding: "utf8",
    maxBuffer: 2 ** 32,
  });
  const time = performance.now() - started;
  if (status !== 0) console.log("The port stopped early:", stderr);
  const answers = stdout.split("\n");
  const different = cases.flatMap((one, index) => {
    const wanted = JSON.stringify(expected[index]);
    // Written again, because the two write some characters differently.
    const found = answers[index] ? JSON.stringify(JSON.parse(answers[index])) : "";
    return wanted === found ? [] : [{ one, wanted, found }];
  });
  different.sort((a, b) => a.one[2].length - b.one[2].length);
  for (const { one, wanted, found } of different.slice(0, Number(values.show))) {
    let at = 0;
    while (wanted[at] === found[at] && at < wanted.length) at++;
    const part = (text) => text.slice(Math.max(at - 80, 0), at + 160);
    console.log(`${step}: ${JSON.stringify(one).slice(0, 700)}\n  original: ${part(wanted)}\n  port:     ${part(found)}`);
  }
  anyDiffers ||= different.length > 0;
  console.log(
    `${step}: ${different.length} of ${cases.length} differ, with ${new Set(expected.map((one) => JSON.stringify(one))).size}` +
      ` kinds of result. Original ${Math.round(originalTime)} ms, port ${Math.round(time)} ms.`,
  );
}
process.exitCode = anyDiffers ? 1 : 0;
