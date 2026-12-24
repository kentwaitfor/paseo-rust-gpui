import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { faultsIn } from "./decisions.mjs";

const NAME = "2026-12-24-keep-it-simple.md";
const template = readFileSync(path.resolve(import.meta.dirname, "../docs/adr/template.md"), "utf8");
const record = template.replace(/<!--.*?-->/g, "Some text.");

test("a filled-in template is a good record", () => {
  assert.deepEqual(faultsIn(NAME, record), []);
});

test("an untouched template is not", () => {
  const faults = faultsIn(NAME, template);
  assert.equal(faults.filter((fault) => fault.endsWith("is empty")).length, 5);
  assert.ok(faults.includes("a hint from the template is left"));
});

test("names need a real date and a short title", () => {
  for (const name of ["keep-it-simple.md", "2026-12-24.md", "2026-13-45-title.md", "2026-12-24-Title.md"]) {
    assert.equal(faultsIn(name, record).length, 1, name);
  }
});

test("only the listed statuses count", () => {
  const withStatus = (status) => faultsIn(NAME, record.replace("Status: proposed", `Status: ${status}`));
  for (const status of ["accepted", "rejected, because it is slow", "replaced by [this](2026-12-25-this.md)"]) {
    assert.deepEqual(withStatus(status), [], status);
  }
  for (const status of ["done", "rejected", "replaced", "accepted by me"]) assert.equal(withStatus(status).length, 1, status);
});

test("a missing heading is a fault, and one in a code block does not count", () => {
  assert.equal(faultsIn(NAME, record.replace("## Other options", "Other options")).length, 1);
  assert.deepEqual(faultsIn(NAME, record.replace("Some text.", "```\n## Example\n```")), []);
});

test("links to files have to lead somewhere", () => {
  const text = record.replace("Some text.", "[a](gone.md#part) [b](https://example.com) [c](#here)");
  assert.deepEqual(faultsIn(NAME, text, () => false), ["the link to gone.md leads nowhere"]);
});
