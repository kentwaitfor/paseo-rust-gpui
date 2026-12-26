import assert from "node:assert/strict";
import test from "node:test";
import { decodeBase64, findInMessage, findPrivateDetails } from "./private-details.mjs";

const names = (text) => findPrivateDetails(text).map(({ name }) => name);
// Put together here, so that this file does not fail the check itself.
const join = (...parts) => parts.join("");

test("each kind is found", () => {
  const letters = "a1B2".repeat(10);
  const samples = {
    "home folder": join("/Us", "ers/somebody/repos"),
    "macOS temporary folder": join("/private/var/fol", "ders/ab/", "x1".repeat(15), "/T"),
    "private Claude link": join("https://claude", ".ai/artifact/Ab12Cd"),
    "email address": join("somebody", "@", "mail.com"),
    "private key": join("-----BEGIN ", "OPENSSH PRIVATE KEY-----"),
    "Anthropic key": join("sk-", "ant-api03-", letters),
    "GitHub token": join("gh", "p_", letters),
    "Google key": join("AI", "za", letters.slice(0, 35)),
    "AWS key": join("AK", "IA", "ABCD1234".repeat(2)),
    "Slack token": join("xo", "xb-", letters),
    "npm token": join("np", "m_", letters.slice(0, 36)),
    "signed web token": join("ey", "J", letters, ".ey", "J", letters, ".", letters),
  };
  for (const [name, sample] of Object.entries(samples)) assert.ok(names(`a ${sample} b`).includes(name), name);
  assert.ok(names(join("sk-", "proj-", letters)).includes("OpenAI key"));
});

test("the dashed form of a temporary folder is found", () => {
  assert.deepEqual(names(join("private-var-fol", "ders-ab-", "x1".repeat(15), "-T")), ["macOS temporary folder"]);
});

test("placeholders and masked paths are allowed", () => {
  const masked = `/private/var/folders/zz/${"0".repeat(30)}/T/paseo-parity`;
  for (const text of [
    masked,
    masked.replaceAll("/", "-"),
    "/Users/alice/project",
    "/home/runner/work",
    "/home/paseo/.paseo",
    "someone@example.com",
    "git@github.com",
    "Signed-off-by: dependabot[bot] <support@github.com>",
    "1+name@users.noreply.github.com",
    "@getpaseo/server@0.22.4",
    "https://claude.ai/settings",
  ]) {
    assert.deepEqual(names(text), [], text);
  }
});

test("the line is given and the value is not", () => {
  const [found] = findPrivateDetails(join("one\ntwo /Us", "ers/somebody/x"));
  assert.deepEqual(found, { name: "home folder", line: 2 });
});

test("terminal output is decoded", () => {
  const data = Buffer.from(join("cd /Us", "ers/somebody/repos && ls")).toString("base64");
  assert.deepEqual(names(decodeBase64(`{"data":"${data}"}`)), ["home folder"]);
});

test("messages may not hold lines that tools add", () => {
  const inMessage = (text) => findInMessage(text).map(({ name }) => name);
  const credit = "line that credits an AI assistant";
  assert.deepEqual(inMessage("fix: x\n\n_Requested by **Somebody**_"), ['"Requested by" line']);
  assert.deepEqual(inMessage("fix: x\n\nCo-Authored-By: Claude Something <noreply@anthropic.com>"), [credit]);
  assert.deepEqual(inMessage("Text\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)"), [credit]);
  assert.deepEqual(inMessage(join("See https://claude", ".ai/code/project/chan_1")), ["private Claude link"]);
  assert.deepEqual(inMessage("feat: drive Claude from Rust\n\nGenerated types are requested by the daemon."), []);
  assert.deepEqual(inMessage("fix: x\n\nCo-authored-by: Alice <1+alice@users.noreply.github.com>"), []);
});
