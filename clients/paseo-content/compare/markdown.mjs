// Reads markdown with Paseo's own reader and with this crate, and shows where the trees differ.
//
//   cargo build --release --manifest-path clients/Cargo.toml -p paseo-content --example tree
//   node clients/paseo-content/compare/markdown.mjs --paseo CHECKOUT [--random 5000] [--seed 1] [--variants 3] [FILE...]
//
// `CHECKOUT` is a copy of Paseo's repository at 0.22.4. Random documents are made of pieces that mean something in
// markdown. Of each file, some variants with mistakes in them are tried too.

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { originalReader } from "./original.mjs";
import { brokenVersion, randomDocument, randomNumbers } from "./random.mjs";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    paseo: { type: "string" },
    random: { type: "string", default: "0" },
    seed: { type: "string", default: "1" },
    variants: { type: "string", default: "0" },
  },
});
const program = path.resolve(import.meta.dirname, "../../target/release/examples/tree");
const readOriginal = await originalReader(values.paseo);
const random = randomNumbers(Number(values.seed));

const clean = (text) => text.replaceAll("\u0001", "").toWellFormed();
const documents = Array.from({ length: Number(values.random) }, () => randomDocument(random));
for (const file of positionals) {
  const text = clean(readFileSync(file, "utf8"));
  documents.push(text);
  for (let variant = 0; variant < Number(values.variants); variant++) documents.push(clean(brokenVersion(text, random)));
}

let different = 0;
for (const breaks of ["soft", "hard"]) {
  const started = performance.now();
  const { stdout, stderr, status } = spawnSync(program, [breaks], {
    input: documents.join("\u0001"),
    encoding: "utf8",
    maxBuffer: 2 ** 31,
  });
  const time = performance.now() - started;
  if (status !== 0) console.log("The port stopped early:", stderr);
  const answers = stdout.split("\n");
  const before = performance.now();
  documents.forEach((text, index) => {
    const expected = JSON.stringify(readOriginal(text, breaks));
    if (expected === answers[index]) return;
    different++;
    if (different > 5) return;
    console.log(`${breaks} breaks: ${JSON.stringify(text).slice(0, 600)}`);
    const found = answers[index] ?? "";
    let at = 0;
    while (expected[at] === found[at] && at < expected.length) at++;
    console.log("  original:", expected.slice(Math.max(at - 80, 0), at + 160));
    console.log("  port:    ", found.slice(Math.max(at - 80, 0), at + 160));
  });
  console.log(`${breaks} breaks: original ${Math.round(performance.now() - before)} ms, port ${Math.round(time)} ms`);
}
console.log(`${different} of ${2 * documents.length} differ.`);
process.exitCode = different ? 1 : 0;
