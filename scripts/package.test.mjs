import assert from "node:assert/strict";
import { test } from "node:test";

import { NAME, PACKAGE, SCHEME, control, debianVersion, desktopEntry, fileNames, holds, infoPlist, isClaudeCode, isTooNew, licenseEntry, remapped } from "./package.mjs";

test("packages are called as Paseo's are", () => {
  const start = NAME.replaceAll(" ", "-");
  assert.deepEqual(fileNames("0.22.4-alpha.1", "arm64"), {
    dmg: `${start}-0.22.4-alpha.1-arm64.dmg`,
    deb: `${start}-0.22.4-alpha.1-arm64.deb`,
    tar: `${start}-0.22.4-alpha.1-arm64.tar.gz`,
  });
  assert.equal(fileNames("0.22.4", "x64").deb, `${start}-0.22.4-amd64.deb`);
});

test("Debian takes an alpha for older than its release", () => {
  assert.equal(debianVersion("0.22.4-alpha.1"), "0.22.4~alpha.1");
  assert.equal(debianVersion("0.22.4"), "0.22.4");
});

test("a Mac gets a version of numbers only, and only our links", () => {
  const plist = infoPlist("0.22.4-alpha.1");
  assert.match(plist, /<key>CFBundleShortVersionString<\/key><string>0\.22\.4<\/string>/);
  assert.ok(plist.includes(`<key>CFBundleURLSchemes</key><array><string>${SCHEME}</string></array>`));
});

test("Linux gets only our links", () => {
  assert.ok(desktopEntry().includes(`\nMimeType=x-scheme-handler/${SCHEME};\n`));
});

test("the file about a .deb has no empty line and ends with one line break", () => {
  const text = control({ version: "0.22.4-alpha.1", architecture: "x64", kilobytes: 12, needs: "libc6 (>= 2.35)" });
  assert.match(text, /^Architecture: amd64$/m);
  assert.doesNotMatch(text, /\n\n/);
  assert.ok(text.endsWith("\n"));
});

test("a package without the text of its license is refused", () => {
  const nameless = { name: "a", version: "1.0.0", license: "MIT", texts: [] };
  assert.throws(() => licenseEntry(nameless), /a@1\.0\.0 \(MIT\) has no license text/);
  assert.match(licenseEntry({ ...nameless, texts: ["Do what you want."] }), /License: MIT\n\nDo what you want\.\n$/);
});

test("a text from the package's own repository is taken where the package has none", () => {
  const entry = licenseEntry({ name: "taffy", version: "0.16.1", license: "MIT", texts: [] });
  assert.match(entry, /Copyright \(c\) 2018 Visly Inc\./);
});

test("the folder of the builder is found in a program", () => {
  const program = (text) => Buffer.from(`\0\x01${text}\0`, "latin1");
  assert.ok(holds(program("/builds/me/src/main.rs"), "/builds/me"));
  assert.ok(!holds(program("/builds/mean/src/main.rs"), "/builds/me"));
});

test("the more exact place counts when a path is replaced", () => {
  const flags = remapped("/builds/me/port", "/builds/me");
  const places = ["/builds/me", "/builds/me/.cargo", "/builds/me/port"];
  assert.deepEqual(flags.map((flag) => flag.split("=")[1]), places);
});

test("Claude Code is told apart from the SDK that starts it", () => {
  assert.ok(isClaudeCode("@anthropic-ai/claude-code"));
  assert.ok(isClaudeCode("@anthropic-ai/claude-agent-sdk-darwin-arm64"));
  assert.ok(!isClaudeCode("@anthropic-ai/claude-agent-sdk"));
  assert.ok(!isClaudeCode("@anthropic-ai/sdk"));
});

test("a system with a newer C library than Paseo's is told apart", () => {
  assert.ok(isTooNew("2.39"));
  assert.ok(isTooNew("2.100"));
  assert.ok(!isTooNew("2.35"));
  assert.ok(!isTooNew("2.4"));
});

test("the system can use the app's short name and its scheme", () => {
  assert.match(PACKAGE, /^[a-z][a-z0-9-]+$/);
  assert.match(SCHEME, /^[a-z][a-z0-9+.-]*$/);
});
