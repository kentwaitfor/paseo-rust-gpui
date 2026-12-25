// Records what Paseo's own package does, for the tests of this crate. It uses the copy that parity installs:
//
//   npm ci --prefix parity
//   node crates/paseo-highlight/compare/record.mjs

import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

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
