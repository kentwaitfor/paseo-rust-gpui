// Colors files with Paseo's own package and with this crate, and shows where they differ. Each file is also tried
// with random mistakes in it, since code in a diff or a chat is often not complete.
//
//   npm ci --prefix parity
//   cargo build --release -p paseo-highlight --example colors
//   node crates/paseo-highlight/compare/differences.mjs [--variants 5] [--seed 1] [--first-lines 0] FILE...

import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { codeBreaker } from "./break-code.mjs";
import { compact, mayFreeze } from "./tokens.mjs";

const ROOT = path.resolve(import.meta.dirname, "../../..");
const parity = createRequire(path.join(ROOT, "parity/package.json"));
const { highlightCodeInSteps } = await import(pathToFileURL(parity.resolve("@getpaseo/highlight")).href);

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    variants: { type: "string", default: "5" },
    seed: { type: "string", default: "1" },
    "first-lines": { type: "string", default: "0" },
    keep: { type: "boolean", default: false },
  },
});

const breakCode = codeBreaker(Number(values.seed));

function colorWithOriginal(code, name) {
  const results = [];
  const steps = highlightCodeInSteps(code, name, { firstLines: Number(values["first-lines"]) });
  for (;;) {
    const { value, done } = steps.next();
    if (value) results.push(compact(value));
    if (done) return results;
  }
}

const folder = mkdtempSync(path.join(tmpdir(), "paseo-highlight-"));
const cases = [];
for (const file of positionals) {
  const code = readFileSync(file, "utf8").toWellFormed();
  for (let variant = 0; variant <= Number(values.variants); variant++) {
    const name = path.join(folder, `${cases.length}-${path.basename(file)}`);
    const text = variant === 0 ? code : breakCode(code);
    writeFileSync(name, text);
    cases.push({ file, variant, name, text });
  }
}

const program = path.join(ROOT, "target/release/examples/colors");
const started = performance.now();
const { stdout, stderr, status } = spawnSync(program, [values["first-lines"]], {
  input: cases.map(({ name }) => `${name}\n`).join(""),
  encoding: "utf8",
  maxBuffer: 2 ** 31,
});
const portTime = performance.now() - started;
if (status !== 0) console.log("The port stopped early:", stderr);
const answers = stdout.split("\n");
let different = 0;
let failed = 0;
let frozen = 0;
let originalTime = 0;
cases.forEach(({ file, variant, name, text }, index) => {
  if (mayFreeze(text, name)) {
    frozen++;
    return;
  }
  const before = performance.now();
  let results;
  try {
    results = colorWithOriginal(text, name);
  } catch (error) {
    failed++;
    if (values.keep) console.log(name, error.message);
    // It can fail on code that is nested thousands of levels deep.
    if (!error.message.includes("failed to advance")) return;
    // Some languages give up on some mistakes. Then the code has no colors here.
    results = [text.split("\n").map((line) => [[line, null]])];
  }
  originalTime += performance.now() - before;
  if (JSON.stringify(results) === answers[index]) return;
  different++;
  if (different > 5) return;
  const lines = results.flat();
  const port = answers[index] ? JSON.parse(answers[index]).flat() : [];
  const line = lines.findIndex((tokens, at) => JSON.stringify(tokens) !== JSON.stringify(port[at]));
  console.log(`${file}, variant ${variant} (${name}), line ${line + 1}`);
  const [expected, found] = [lines[line], port[line] ?? []];
  const token = expected.findIndex((token, at) => JSON.stringify(token) !== JSON.stringify(found[at]));
  const shown = (tokens) => JSON.stringify(tokens.slice(Math.max(token - 2, 0), token + 3)).slice(0, 300);
  console.log(`  from token ${token + 1}:`);
  console.log("  original:", shown(expected));
  console.log("  port:    ", shown(found));
});
if (!values.keep) rmSync(folder, { recursive: true });
const seconds = (time) => (time / 1000).toFixed(1);
if (frozen) console.log(`${frozen} were left out, because the original may freeze.`);
if (failed) console.log(`The original failed on ${failed}.`);
console.log(`${different} of ${cases.length} differ. Original ${seconds(originalTime)} s, port ${seconds(portTime)} s.`);
process.exitCode = different || status ? 1 : 0;
