#!/usr/bin/env node
// Fails if a file that Git keeps, or would add, holds something private. It never prints the value it found.
// It knows common forms only, so it does not replace reading your changes.
//
//   --base <commit>    also search the messages and authors of the commits since this one
//   PR_TITLE, PR_BODY  a pull request's title and description, searched when they are set

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const ROOT = path.resolve(import.meta.dirname, "..");

/** Home folders that belong to nobody: placeholders, and accounts of build machines and containers, as `paseo` in Paseo's image. */
const NOBODY = new Set(["user", "username", "you", "me", "name", "alice", "bob", "test", "example", "runner", "node", "paseo", "shared"]);
/** Domains reserved for examples, and addresses that GitHub and Git use in place of real ones. */
/** `support@github.com` signs off Dependabot's commits. */
const NOT_AN_ADDRESS = /@(?:[\w-]+\.)*(?:example\.(?:com|org|net)|example|test|invalid|localhost|users\.noreply\.github\.com)$|^(?:git|noreply)@|^support@github\.com$/i;

const RULES = [
  {
    name: "home folder",
    pattern: /(?:\/(?:Users|home)\/|[A-Z]:\\+Users\\+)([A-Za-z0-9][\w.-]*)/g,
    allow: ([, user]) => NOBODY.has(user.toLowerCase()),
  },
  // macOS gives every account a temporary folder with an ID of its own. Its masked form is all zeros.
  { name: "macOS temporary folder", pattern: /var[/-]folders[/-]\w\w[/-](\w{20,})/g, allow: ([, id]) => /^0+$/.test(id) },
  { name: "private Claude link", pattern: /claude\.ai\/(?:artifact|code\/|chat\/|project\/|share\/)[\w/-]+/g },
  {
    name: "email address",
    pattern: /(?<![\w.%+/-])[A-Za-z0-9][\w.%+-]{0,63}@(?:[A-Za-z0-9-]{1,63}\.){1,8}[A-Za-z]{2,24}(?![\w-])/g,
    allow: ([address]) => NOT_AN_ADDRESS.test(address),
  },
  { name: "private key", pattern: /-----BEGIN (?:[A-Z]+ )*PRIVATE KEY-----/g },
  { name: "Anthropic key", pattern: /\bsk-ant-[\w-]{20,}/g },
  { name: "OpenAI key", pattern: /\bsk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{32,}/g },
  { name: "GitHub token", pattern: /\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_\w{30,})/g },
  { name: "Google key", pattern: /\bAIza[\w-]{35}/g },
  { name: "AWS key", pattern: /\b(?:AKIA|ASIA)[A-Z0-9]{16}\b/g },
  { name: "Slack token", pattern: /\bxox[abeprs]-[\w-]{10,}/g },
  { name: "npm token", pattern: /\bnpm_[A-Za-z0-9]{36}\b/g },
  { name: "signed web token", pattern: /\beyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}/g },
];

/**
 * Lines that tools add to commit messages and pull requests. A squash merge copies the co-authors of
 * every commit to `main`, even when its own message is only a title.
 */
const MESSAGE_RULES = [
  { name: '"Requested by" line', pattern: /^[\s_*]*Requested by\b/gim },
  { name: "line that credits an AI assistant", pattern: /^Co-authored-by:.*(?:\bClaude\b|@anthropic\.com)|Generated (?:with|by) \[?Claude\b/gim },
];

/** What was found in a text: the kind and the line, never the value. */
export function findPrivateDetails(text, rules = RULES) {
  const found = [];
  for (const { name, pattern, allow } of rules) {
    for (const match of text.matchAll(pattern)) {
      if (!allow?.(match)) found.push({ name, line: text.slice(0, match.index).split("\n").length });
    }
  }
  return found;
}

/** The same for a commit message, or a pull request's title or description. */
export function findInMessage(text) {
  return findPrivateDetails(text, [...RULES, ...MESSAGE_RULES]);
}

/** Terminal output in the recordings is base64, so what it says is hidden from a plain search. */
export function decodeBase64(text) {
  return [...text.matchAll(/"((?:[A-Za-z0-9+/]{4}){4,}(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?)"/g)]
    .map(([, data]) => Buffer.from(data, "base64").toString("utf8"))
    .join("\n");
}

function git(...args) {
  const run = spawnSync("git", args, { cwd: ROOT, encoding: "utf8", maxBuffer: 2 ** 28 });
  if (run.status !== 0) throw new Error(`git ${args[0]} failed: ${run.stderr}`);
  return run.stdout;
}

/** The commits since `base`, each with its authors and message. Trial merges by GitHub are left out. */
function commitsSince(base) {
  return git("log", "--no-merges", "-z", "--format=%h%n%an <%ae>%n%cn <%ce>%n%B", `${base}..HEAD`)
    .split("\0")
    .filter(Boolean)
    .map((entry) => {
      const end = entry.indexOf("\n");
      return { place: `commit ${entry.slice(0, end)}`, text: entry.slice(end + 1) };
    });
}

function main() {
  const { base } = parseArgs({ options: { base: { type: "string" } } }).values;
  const messages = base ? commitsSince(base) : [];
  if (process.env.PR_TITLE) messages.push({ place: "pull request title", text: process.env.PR_TITLE });
  if (process.env.PR_BODY) messages.push({ place: "pull request description", text: process.env.PR_BODY });
  const files = [...new Set(git("ls-files", "--cached", "--others", "--exclude-standard", "-z").split("\0").filter(Boolean))];
  let count = 0;
  for (const { place, text } of messages) {
    const found = findInMessage(text);
    for (const { name, line } of found) console.error(`${place}, line ${line}: ${name}`);
    count += found.length;
  }
  for (const file of files) {
    let data;
    try {
      data = readFileSync(path.join(ROOT, file));
    } catch (error) {
      if (error.code === "ENOENT" || error.code === "EISDIR") continue; // deleted here, or a submodule
      throw error;
    }
    const text = data.toString("utf8");
    const found = findPrivateDetails(text);
    if (file.startsWith("parity/captures/")) {
      for (const { name } of findPrivateDetails(decodeBase64(text))) found.push({ name: `${name}, in terminal output`, line: 1 });
    }
    for (const { name } of findPrivateDetails(file)) found.push({ name: `${name}, in the file's name`, line: 1 });
    for (const { name, line } of found) console.error(`${file}:${line}: ${name}`);
    count += found.length;
  }
  console.log(`Searched ${files.length} files and ${messages.length} messages. Found ${count} private details.`);
  if (count > 0) process.exitCode = 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) main();
