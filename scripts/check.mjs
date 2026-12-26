#!/usr/bin/env node
// Runs the port's checks, on the Mac and on GitHub alike. docs/checks.md explains when each runs.
//
//   node scripts/check.mjs                 what changed since main, uncommitted work included
//   node scripts/check.mjs all             everything
//   --base <commit>    compare with this commit instead of main
//   --only <names>     run only these checks, separated by commas
//   --seed <number>    also try this set of random messages in wire-schema and stories in client-original
//   --list             name the checks without running them
//   --caches           name the build caches that the checks can use, for .github/actions/setup

import { spawn, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { availableParallelism } from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const ROOT = path.resolve(import.meta.dirname, "..");
const RUST = /^(Cargo\.(toml|lock)|rust-toolchain\.toml|\.cargo\/.*|crates\/.*)$/;
/** A change to any of these can affect every crate. */
const EVERY_CRATE = /^(Cargo\.(toml|lock)|rust-toolchain\.toml|\.cargo\/.*|parity\/captures\/.*)$/;
/** A change to the checks themselves runs all of them. */
const CHECKS = /^(scripts\/.*|\.github\/(workflows|actions)\/.*)$/;
/** The clients have a workspace of their own, and share only these crates with the daemon. */
const CLIENTS = /^(clients\/.*|crates\/paseo-(highlight|protocol|screen)\/.*|rust-toolchain\.toml|\.cargo\/.*)$/;
/** The program that runs Chromium has one too, and shares its messages and pictures with the clients. */
const BROWSER = /^(browser\/.*|clients\/paseo-browser-(link|surfaces)\/.*|rust-toolchain\.toml|\.cargo\/.*)$/;
const WEB = "wasm32-unknown-unknown";
const PARITY = /^parity\/(src|captures)\/|^parity\/[^/]+\.json$/;

/** GPUI's libraries for the keyboard and fonts, which GitHub's machines lack. Whatever builds the clients needs them. */
function librariesOfGpui() {
  if (!process.env.GITHUB_ACTIONS || process.platform !== "linux") return [];
  const install = "sudo apt-get install -y -qq --no-install-recommends libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-dev";
  return [["sh", "-c", `pkg-config --exists fontconfig xkbcommon xkbcommon-x11 || { sudo apt-get update -qq && ${install}; }`]];
}

/**
 * Each check names the folder or file it needs, the changed files that call for it, and its
 * commands. `system` limits a check to one operating system. One with `onlyNamed` runs when `--only` names it.
 * `caches` are those of GitHub's build caches that it can use.
 */
export const CHECKS_IN_ORDER = [
  {
    name: "check-script",
    needs: "scripts/check.test.mjs",
    when: CHECKS,
    commands: () => [["node", "--test", "scripts/check.test.mjs", "scripts/private-details.test.mjs", "scripts/queue-approval.test.mjs", "scripts/decisions.test.mjs", "scripts/drop-own-builds.test.mjs", "scripts/upstream-map.test.mjs"]],
  },
  {
    name: "private-details",
    needs: "scripts/private-details.mjs",
    when: () => true,
    commands: ({ base }) => [["node", "scripts/private-details.mjs", ...(base ? ["--base", base] : [])]],
  },
  {
    name: "decisions",
    needs: "docs/adr",
    when: /^docs\/adr\//,
    commands: () => [["node", "scripts/decisions.mjs"]],
  },
  {
    // A new file can come from any change, so all of them call for it.
    name: "upstream-map",
    needs: "scripts/upstream-map.mjs",
    when: () => true,
    commands: () => [["node", "scripts/upstream-map.mjs"]],
  },
  {
    name: "format",
    needs: "Cargo.toml",
    when: RUST,
    commands: () => [["cargo", "fmt", "--all", "--check"]],
  },
  {
    name: "lint",
    caches: ["daemon"],
    needs: "Cargo.toml",
    when: RUST,
    commands: ({ crates }) => [
      ["cargo", "clippy", "--locked", ...crates, "--all-targets", "--", "-D", "warnings"],
    ],
  },
  {
    name: "test",
    caches: ["daemon"],
    needs: "Cargo.toml",
    when: (file) => RUST.test(file) || EVERY_CRATE.test(file),
    commands: ({ crates }) => [["cargo", "test", "--locked", ...crates]],
  },
  {
    name: "wire-schema",
    caches: ["daemon", "npm"],
    needs: "tools/protocol-gen/package.json",
    when: /^(Cargo\.(toml|lock)|rust-toolchain\.toml|crates\/paseo-protocol\/.*|tools\/protocol-gen\/.*)$/,
    folder: "tools/protocol-gen",
    commands: ({ seed }) => [
      ["npm", "ci", "--no-audit", "--no-fund"],
      ["npm", "run", "typecheck"],
      // Without a seed it makes its own fixed sets, which hold past faults. A seed adds one more set.
      ["npm", "run", "compare"],
      ...(seed ? [["npm", "run", "compare", "--", "--seed", seed]] : []),
    ],
  },
  {
    // Tests both systems' recordings wherever it runs, so one system is enough.
    name: "comparison-tool",
    caches: ["npm"],
    needs: "parity/package.json",
    when: PARITY,
    system: "linux",
    folder: "parity",
    commands: () => [
      ["npm", "ci", "--no-audit", "--no-fund"],
      ["npm", "run", "typecheck"],
      ["node", "--test", "src/checker.test.ts", "src/screens/*.test.ts"],
    ],
  },
  {
    // The original daemon against its own recordings and the process contract.
    name: "original-daemon",
    caches: ["npm"],
    needs: "parity/package.json",
    when: PARITY,
    folder: "parity",
    commands: () => [
      ["npm", "ci", "--no-audit", "--no-fund"],
      ["npm", "run", "check"],
      ["node", "--test", "src/process.test.ts", "src/commands.test.ts"],
    ],
  },
  {
    // Made-up actions on the original daemon and the port's, always the same ones.
    name: "daemon-random",
    caches: ["daemon", "npm"],
    needs: "parity/daemon-tests/random/play.ts",
    when: (file) => RUST.test(file) || /^parity\/(src|daemon-tests\/(random|stand-ins|support))\/|^parity\/(daemon-tests\/)?[^/]+\.(json|mjs)$/.test(file),
    folder: "parity",
    commands: () => [
      ["npm", "ci", "--no-audit", "--no-fund"],
      ["npm", "ci", "--no-audit", "--no-fund", "--prefix", "daemon-tests"],
      ["cargo", "test", "--locked", "--manifest-path", "../Cargo.toml", "-p", "paseo-daemon", "--test", "random", "--", "--ignored"],
    ],
  },
  {
    name: "client-format",
    needs: "clients/Cargo.toml",
    when: CLIENTS,
    folder: "clients",
    commands: () => [["cargo", "fmt", "--all", "--check"]],
  },
  {
    name: "client-lint",
    caches: ["clients"],
    needs: "clients/Cargo.toml",
    when: CLIENTS,
    folder: "clients",
    commands: ({ web }) => [
      ...librariesOfGpui(),
      ["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"],
      // Only `npm run port-speed` in `parity` needs it.
      ["cargo", "clippy", "--locked", "-p", "paseo-ui", "--features", "measure", "--", "-D", "warnings"],
      // GitHub's machines start without the browser's target. On your own you decide.
      ...(process.env.GITHUB_ACTIONS ? [["rustup", "target", "add", WEB]] : []),
      ...(web || process.env.GITHUB_ACTIONS
        ? [["cargo", "clippy", "--locked", "--workspace", "--target", WEB, "--", "-D", "warnings"]]
        : [["echo", `Skipped the browser, because Rust's ${WEB} target is not installed here`]]),
    ],
  },
  {
    name: "client-test",
    caches: ["clients"],
    needs: "clients/Cargo.toml",
    when: CLIENTS,
    folder: "clients",
    commands: () => [["cargo", "test", "--locked", "--workspace"]],
  },
  {
    // The clients with the original client and daemon, which are installed in parity.
    name: "client-original",
    caches: ["clients", "npm"],
    needs: "clients/compare/check.mjs",
    when: (file) => CLIENTS.test(file) || /^parity\/(src\/daemon\.ts|package(-lock)?\.json)$/.test(file),
    folder: "parity",
    commands: ({ seed }) => [
      // It can run without `client-lint`, or before it.
      ...librariesOfGpui(),
      ["npm", "ci", "--no-audit", "--no-fund"],
      ["node", "../clients/compare/check.mjs", ...(seed ? ["--seed", seed] : [])],
    ],
  },
  {
    name: "browser-format",
    needs: "browser/Cargo.toml",
    when: BROWSER,
    folder: "browser",
    commands: () => [["cargo", "fmt", "--all", "--check"]],
  },
  {
    // Without Chromium's files, so nothing is linked or run.
    name: "browser-lint",
    needs: "browser/Cargo.toml",
    when: BROWSER,
    folder: "browser",
    commands: () => [
      ["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--features", "without-chromium", "--", "-D", "warnings"],
    ],
  },
  {
    // Downloads Chromium and starts it. Ubuntu has to allow its sandbox first, as browser/README.md describes.
    name: "browser-test",
    needs: "browser/build.mjs",
    when: BROWSER,
    onlyNamed: true,
    folder: "browser",
    commands: () => [["node", "build.mjs", "--test"]],
  },
];

const matches = (when, file) => (typeof when === "function" ? when(file) : when.test(file));

/** Picks the checks for the changed files. `null` means everything changed. */
export function choose(changed, { system = process.platform, exists = () => true, only } = {}) {
  const everything = changed === null || changed.some((file) => CHECKS.test(file));
  return CHECKS_IN_ORDER.filter(
    (check) =>
      exists(check.needs) &&
      (!check.system || check.system === system) &&
      (only ? only.includes(check.name) : !check.onlyNamed) &&
      (everything || changed.some((file) => matches(check.when, file))),
  );
}

/** The names of the build caches that these checks can use. */
export function cachesOf(checks) {
  return [...new Set(checks.flatMap(({ caches = [] }) => caches))].sort();
}

/**
 * The Cargo options for the crates that changed and all crates that depend on them. `packages`
 * gives each crate's name, its folder and the names of the workspace crates it uses.
 */
export function crateOptions(changed, packages) {
  if (changed === null || changed.some((file) => EVERY_CRATE.test(file) || CHECKS.test(file))) {
    return ["--workspace"];
  }
  const chosen = new Set();
  for (const file of changed.filter((name) => name.startsWith("crates/"))) {
    const owner = packages.find(({ folder }) => file.startsWith(`${folder}/`));
    // A file of a crate that is gone, or of none: be safe.
    if (!owner) return ["--workspace"];
    chosen.add(owner.name);
  }
  for (let before = -1; before !== chosen.size; ) {
    before = chosen.size;
    for (const { name, uses } of packages) {
      if (uses.some((used) => chosen.has(used))) chosen.add(name);
    }
  }
  return chosen.size === 0 ? ["--workspace"] : [...chosen].sort().flatMap((name) => ["-p", name]);
}

function output(command, args) {
  const run = spawnSync(command, args, { cwd: ROOT, encoding: "utf8", maxBuffer: 2 ** 28 });
  return run.status === 0 ? run.stdout : null;
}

/** The changed files, or `null` when the base is unknown here and everything has to run. */
function changedSince(base) {
  const start = output("git", ["merge-base", base, "HEAD"])?.trim();
  if (!start) return null;
  // Without renames, a moved file counts at both its old and its new place.
  const changed = output("git", ["diff", "--name-only", "--no-renames", "-z", start]);
  const added = output("git", ["ls-files", "--others", "--exclude-standard", "-z"]);
  if (changed === null || added === null) return null;
  return `${changed}${added}`.split("\0").filter(Boolean);
}

function workspacePackages() {
  const json = output("cargo", ["metadata", "--no-deps", "--format-version", "1", "--locked"]);
  if (json === null) throw new Error("cargo metadata failed. Is Cargo.lock up to date?");
  const { packages, workspace_root: root } = JSON.parse(json);
  const names = new Set(packages.map(({ name }) => name));
  return packages.map(({ name, manifest_path: manifest, dependencies }) => ({
    name,
    folder: path.relative(root, path.dirname(manifest)),
    uses: dependencies.map((dependency) => dependency.name).filter((used) => names.has(used)),
  }));
}

/** Runs one command. `held` collects its output instead of showing it. */
function run([command, ...args], folder, held) {
  return new Promise((resolve) => {
    const child = spawn(command, args, { cwd: folder, stdio: held ? ["ignore", "pipe", "pipe"] : "inherit" });
    child.stdout?.on("data", (data) => held.push(data));
    child.stderr?.on("data", (data) => held.push(data));
    child.on("error", (error) => resolve(error.message));
    child.on("close", (code, signal) => resolve(code === 0 ? undefined : `${command} ended with ${signal ?? code}`));
  });
}

/** Side by side, each check's output is shown in one piece when it ends. */
async function runCheck(check, context, sideBySide) {
  const started = Date.now();
  const held = sideBySide ? [] : undefined;
  const say = (line) => (held ? held.push(Buffer.from(`${line}\n`)) : console.log(line));
  if (held) console.log(`Started ${check.name}`);
  let failed;
  for (const command of check.commands(context)) {
    say(`\n== ${check.name}: ${command.join(" ")}`);
    failed = await run(command, path.join(ROOT, check.folder ?? "."), held);
    if (failed) break;
  }
  if (held) process.stdout.write(Buffer.concat(held));
  return { name: check.name, failed, seconds: Math.round((Date.now() - started) / 1000) };
}

async function main() {
  const { values: options, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      base: { type: "string", default: "origin/main" },
      only: { type: "string" },
      seed: { type: "string" },
      list: { type: "boolean", default: false },
      caches: { type: "boolean", default: false },
    },
  });
  const level = positionals[0] ?? "changed";
  if (!["changed", "all"].includes(level) || positionals.length > 1) {
    throw new Error("Usage: node scripts/check.mjs [changed|all] [--base commit] [--only names] [--seed number] [--list] [--caches]");
  }
  const only = options.only?.split(",");
  const unknown = only?.filter((name) => !CHECKS_IN_ORDER.some((check) => check.name === name));
  if (unknown?.length) throw new Error(`No such check: ${unknown.join(", ")}`);

  const changed = level === "all" ? null : changedSince(options.base);
  if (level === "changed" && changed === null) console.error(`${options.base} is not known here, so everything runs.`);
  const base = changed === null ? undefined : options.base;
  const chosen = choose(changed, { only, exists: (name) => existsSync(path.join(ROOT, name)) });
  if (options.caches) {
    console.log(cachesOf(chosen).join(" "));
    return;
  }
  if (chosen.length === 0) {
    console.log("Nothing that changed needs a check.");
    return;
  }
  const crates = chosen.some(({ name }) => name === "lint" || name === "test")
    ? crateOptions(changed, changed === null ? [] : workspacePackages())
    : [];
  const libraries = output("rustc", ["--print", "target-libdir", "--target", WEB])?.trim();
  const web = Boolean(libraries && existsSync(libraries));
  console.log(`Checks: ${chosen.map(({ name }) => name).join(", ")}`);
  if (options.list) return;

  // Checks in one lane share a build or an install, so they take turns. A small machine runs one
  // lane at a time, because the daemon checks have time limits.
  const lane = ({ folder }) => (["parity", "clients", "browser"].includes(folder) ? folder : "rust");
  const lanes = Object.values(Object.groupBy(chosen, lane));
  const sideBySide = lanes.length > 1 && availableParallelism() >= 8;
  const results = [];
  const runLane = async (lane) => {
    for (const check of lane) results.push(await runCheck(check, { crates, web, seed: options.seed, base }, sideBySide));
  };
  if (sideBySide) await Promise.all(lanes.map(runLane));
  else for (const lane of lanes) await runLane(lane);
  console.log();
  for (const { name, failed, seconds } of results) {
    console.log(`${failed ? "FAIL" : "ok  "} ${name} (${seconds} s)${failed ? `: ${failed}` : ""}`);
  }
  if (results.some(({ failed }) => failed)) process.exitCode = 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  try {
    await main();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 2;
  }
}
