// Records what Paseo's own reader makes of the samples and of random documents, for the tests of this crate.
//
//   node clients/paseo-content/compare/record.mjs --paseo CHECKOUT [--packages FOLDER]
//
// `CHECKOUT` is a copy of Paseo's repository at 0.22.4 whose packages are installed, or `--packages` is a folder with
// them.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { findPrivateDetails } from "../../../scripts/private-details.mjs";
import { originalReader } from "./original.mjs";
import { originalPreparation } from "./preparation-original.mjs";
import { randomOptions, randomText, STEPS } from "./preparation-random.mjs";
import { randomDocument, randomNumbers } from "./random.mjs";

const { values } = parseArgs({ options: { paseo: { type: "string" }, packages: { type: "string" } } });
const read = await originalReader(values.paseo);
const TESTS = path.resolve(import.meta.dirname, "../tests");

const samples = readdirSync(path.join(TESTS, "markdown")).sort();
const random = randomNumbers(1);
const sample = (name) => readFileSync(path.join(TESTS, "markdown", name), "utf8");
const documents = [
  ...samples.map(sample),
  "", "\n", " ", "a", "a\r\nb\rc", "ends\u0000 here", "<!", "-", "[a]: b", "[a]: b\n===", "|a|\n|-|",
  // An item that starts with two empty lines ends its list, but only if its own place in the text allows it.
  "  - x\n\n\n    more\n", "   - x\n\n\n     more\n", "-\n\n  a\n", "- \n\n\n  a\n",
  // A title that more text follows.
  "[a]: b 'c\nd' e", "[a]: b 'c' d",
  "- before\n  <video src=a>\n  after",
  ...Array.from({ length: 400 }, () => randomDocument(random).toWellFormed()),
];
// Pieces next to each other can look like somebody's address, which the check of this repository can't tell from one.
const isPublic = (lines) => !findPrivateDetails(lines).length;
const lines = documents
  .flatMap((text) => ["soft", "hard"].map((breaks) => JSON.stringify([breaks, text, read(text, breaks)])))
  .filter(isPublic);
writeFileSync(path.join(TESTS, "original-markdown.json"), `[\n${lines.join(",\n")}\n]\n`);

const prepare = await originalPreparation(values.paseo, values.packages);
const cases = STEPS.flatMap((step) => {
  const texts = Array.from({ length: 200 }, () => randomText(step, random));
  // The results of a growing text are many.
  const longest = { stream: 80, compared: 4000 }[step];
  const chosen = longest ? texts.filter((text) => text.length < longest) : [...texts, ...samples.map(sample)];
  return chosen.map((text) => [step, randomOptions(step, random), text]);
});
// A page has every letter of every line, so only small ones are kept.
const isSmall = (result) => !result.startsWith('["page"') || result.length < 12_000;
const results = cases.map((one) => `${JSON.stringify(one)}\n${JSON.stringify(prepare(one))}`).filter(isSmall).filter(isPublic);
writeFileSync(path.join(TESTS, "original-preparation.jsonl"), `${results.join("\n")}\n`);
