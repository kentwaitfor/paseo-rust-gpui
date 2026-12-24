#!/usr/bin/env node
// Checks the form of the decision records in docs/adr. docs/adr/README.md describes it.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const FOLDER = path.resolve(import.meta.dirname, "../docs/adr");
const NOT_RECORDS = new Set(["README.md", "template.md"]);
const HEADINGS = ["The question", "The decision", "Other options", "What this costs and brings", "How to check it"];
const STATUS = /^Status: (?:proposed|accepted|rejected, because \S.*|replaced by \[[^\]]+\]\([^)]+\))$/;

/** What is wrong with one record, in words. `exists` says whether a link's target is there. */
export function faultsIn(name, text, exists = () => true) {
  const faults = [];
  const date = /^(\d{4}-\d{2}-\d{2})-[a-z0-9]+(?:-[a-z0-9]+)*\.md$/.exec(name)?.[1];
  if (!date) faults.push("the name is not like 2026-12-24-short-title.md");
  else if (Number.isNaN(Date.parse(date))) faults.push(`${date} is not a date`);

  // Examples in code blocks are not part of the record's own form.
  const lines = text.replace(/^```[\s\S]*?^```/gm, "(code)").split("\n");
  if (!/^# \S/.test(lines[0])) faults.push("the first line is not a title");
  if (!STATUS.test(lines[2] ?? "")) faults.push("the third line is not a status that the README lists");

  const parts = lines.join("\n").split(/^## /m).slice(1);
  const headings = parts.map((part) => part.split("\n", 1)[0].trim());
  if (headings.join("\n") !== HEADINGS.join("\n")) faults.push(`the headings are not: ${HEADINGS.join(", ")}`);
  for (const [index, part] of parts.entries()) {
    const content = part.slice(part.indexOf("\n")).replace(/<!--[\s\S]*?-->/g, "").trim();
    if (!part.includes("\n") || !content) faults.push(`"${headings[index]}" is empty`);
  }
  if (text.includes("<!--")) faults.push("a hint from the template is left");

  for (const [, target] of lines.join("\n").matchAll(/\]\(([^)\s]+)\)/g)) {
    const file = target.split("#")[0];
    if (file && !/^[a-z]+:/i.test(file) && !exists(file)) faults.push(`the link to ${file} leads nowhere`);
  }
  return faults;
}

function main() {
  const entries = readdirSync(FOLDER, { withFileTypes: true }).filter(({ name }) => !NOT_RECORDS.has(name));
  let count = 0;
  for (const entry of entries) {
    const faults = entry.isFile()
      ? faultsIn(entry.name, readFileSync(path.join(FOLDER, entry.name), "utf8"), (file) => existsSync(path.join(FOLDER, file)))
      : ["records lie directly in docs/adr, without folders"];
    for (const fault of faults) console.error(`docs/adr/${entry.name}: ${fault}`);
    count += faults.length;
  }
  console.log(`Checked ${entries.length} decision records. Found ${count} faults.`);
  if (count > 0) process.exitCode = 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) main();
