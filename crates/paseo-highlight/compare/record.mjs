// Records what Paseo's own package does, for the tests of this crate. It uses the copy that parity installs:
//
//   npm ci --prefix parity
//   node --stack-size=4000 crates/paseo-highlight/compare/record.mjs
//
// The larger stack is for the deeply nested code, which the package reads with recursion.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

import { codeBreaker } from "./break-code.mjs";
import { compact, mayFreeze } from "./tokens.mjs";

const TESTS = path.resolve(import.meta.dirname, "../tests");
const PACKAGE = createRequire(path.resolve(import.meta.dirname, "../../../parity/package.json"))
  .resolve("@getpaseo/highlight");
const original = await import(pathToFileURL(PACKAGE).href);

function write(name, value) {
  writeFileSync(path.join(TESTS, name), `${JSON.stringify(value, null, 1)}\n`);
}

const themes = original.SYNTAX_THEME_OPTIONS.map(({ id, label }) => ({
  id,
  label,
  light: original.resolveSyntaxColors(id, "light"),
  dark: original.resolveSyntaxColors(id, "dark"),
}));
write("original-themes.json", themes);

const extensions = original.getSupportedExtensions();
const RUBY = ["Gemfile", "Rakefile", "Guardfile", "Capfile", "Podfile", "Vagrantfile", "Brewfile", "Berksfile"];
const names = [
  ...extensions.flatMap((extension) => [extension, `a.${extension}`, `A.${extension.toUpperCase()}`]),
  ...[...RUBY, "Thorfile", "Fastfile", "Appfile", "Dangerfile", "CMakeLists.txt", "Dockerfile"].flatMap((name) => [
    name, `app/${name}`, `dir.with.dots\\${name}`, name.toLowerCase(), name.toUpperCase(), `${name}.lock`, `x${name}`,
  ]),
  "", ".", "..", ".ts", "a.", "a.b.ts", "a.ts.txt", "Makefile", "src/ts", "src\\ts", "bin/bash", "src/.ts", "ts/", "a.ts/",
  "typescript", "text", "a.xyz", "a.txt", "Dockerfile.dev", "a b.ts", "é.py", "a.Py", "TS", "a.ts ", " ts",
];
// Two names have the same language if the package answers with the same object.
const languages = new Map();
write("original-languages.json", {
  extensions,
  files: names.map((name) => {
    const language = original.getLanguageForFile(name);
    if (language && !languages.has(language)) languages.set(language, name);
    return [name, languages.get(language) ?? null];
  }),
});

const plain = ["", "\n", "a", "a\nb", "a\r\nb\r\n", "\n\n x\n", "ä\u2028b\n😀"];
write("original-plain.json", plain.map((code) => [code, original.highlightCode(code, "notes.txt")]));

// Files in many languages, and what becomes of them with some mistakes. A hash is enough for those, because
// `differences.mjs` can show where they differ.
const SAMPLES = path.join(TESTS, "samples");
function hash(text) {
  let value = 0xcbf29ce484222325n;
  for (const byte of Buffer.from(text)) value = BigInt.asUintN(64, (value ^ BigInt(byte)) * 0x100000001b3n);
  return value.toString(16);
}
const hashOf = (code, file) => hash(JSON.stringify(compact(original.highlightCode(code, file))));
const colors = readdirSync(SAMPLES).map((file) => {
  const code = readFileSync(path.join(SAMPLES, file), "utf8");
  const breakCode = codeBreaker(1);
  const steps = original.highlightCodeInSteps(code, file, { firstLines: 3 });
  let firstLines = steps.next();
  while (!firstLines.value) firstLines = steps.next();
  const broken = Array.from({ length: 12 }, () => breakCode(code)).filter((text) => !mayFreeze(text, file));
  return {
    file,
    lines: compact(original.highlightCode(code, file)),
    firstLines: hash(JSON.stringify(compact(firstLines.value))),
    broken: broken.map((text) => [hashOf(text, file), text]),
  };
});
// One line for each line of code and for each broken one.
const inLines = (items) => `[\n${items.map((item) => `  ${JSON.stringify(item)}`).join(",\n")}\n ]`;
const files = colors.map(({ file, lines, firstLines, broken }) =>
  `{\n "file": "${file}",\n "firstLines": "${firstLines}",\n "lines": ${inLines(lines)},\n "broken": ${inLines(broken)}\n}`);
writeFileSync(path.join(TESTS, "original-colors.json"), `[\n${files.join(",\n")}\n]\n`);

// Long or deeply nested code, where Lezer keeps its tree in other ways: a start, a piece, how often it comes, an end.
const long = [
  ["a.js", "(", "a, ", 400, "b).name()"],
  ["a.py", "(", "a, ", 400, "b).name()"],
  ["a.cpp", "l//p\n\n", "// A comment that is as long as many others.\n", 24, "\n#ifdef A_NAME\n\nANOTHER_NAME::p"],
  ["a.cpp", "l//p\n\n", "// A comment that is as long as many others.\n", 21, "\n#ifdef A_NAMEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEEE\n\nANOTHER_NAME::p"],
  ["a.yaml", " #", "\n", 1, ":"],
  ["a.js", "", "a + ", 2000, "b"],
  ["a.java", "x = ", "f(", 1500, "1"],
  ["a.json", "", '"${', 3000, ""],
  ["a.json", "", '{"a": [', 3000, "1"],
  ["a.py", "", "{\n ", 3000, "1"],
  ["a.php", "<?php ", "x?:", 3000, "1"],
  ["a.sh", "", '"$(', 5000, "a"],
  ["a.rb", "", '"#{', 5000, "a"],
  ["a.kt", "", "/* ", 5000, "a"],
  ["a.sql", "", "a ", 5010, "b"],
  ["a.cs", "", '$"{', 3000, "a"],
  ["a.nix", "", '"${', 3000, "a"],
  ["a.tf", "a = ", '"${', 700, "b"],
  ["a.ex", "", '"#{', 3000, "a"],
  ["a.html", "", "<li><ul>", 1500, "a"],
  ["a.svelte", "", "<li><ul>", 1500, "{a}"],
  ["a.svelte", "", "{#if a}", 1500, "{b}"],
  ["a.astro", "<p>", "a {b} ", 500, "</p>"],
  ["a.astro", "{", "`${", 40, "a"],
  ["a.vue", "<p>", "a {{ b }} ", 500, "</p>"],
  ["a.md", "", "> ", 3000, "*a*"],
  ["a.md", "", "- ", 1500, "*a*"],
  ["a.md", "", "*a ", 1500, "b*"],
  ["a.md", "", "![", 1000, "a](b)"],
  ["a.md", "a <", "s@example.com", 20, ""],
  // At the end of the code there are several ways to go on, with nearly the same score.
  ["a.ex", "b]a~r//['''\n'''~U\"\"}\"e-x\"~s||b:1}\n\"a\" é\"\"\"", "he", 1, ""],
];
write("original-long.json", long.map(([file, start, piece, count, end]) =>
  [file, start, piece, count, end, hashOf(start + piece.repeat(count) + end, file)]));
