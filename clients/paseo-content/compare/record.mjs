// Records what Paseo's own reader makes of the samples and of random documents, for the tests of this crate.
//
//   node clients/paseo-content/compare/record.mjs --paseo CHECKOUT
//
// `CHECKOUT` is a copy of Paseo's repository at 0.22.4.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

import { findPrivateDetails } from "../../../scripts/private-details.mjs";
import { originalReader } from "./original.mjs";
import { randomDocument, randomNumbers } from "./random.mjs";

const { values } = parseArgs({ options: { paseo: { type: "string" } } });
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
const lines = documents
  .flatMap((text) => ["soft", "hard"].map((breaks) => JSON.stringify([breaks, text, read(text, breaks)])))
  // Pieces next to each other can look like somebody's address, which the check of this repository can't tell from one.
  .filter((line) => !findPrivateDetails(line).length);
writeFileSync(path.join(TESTS, "original-markdown.json"), `[\n${lines.join(",\n")}\n]\n`);
