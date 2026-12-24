// Runs the tests on the original daemon and on another one, and lists every test that fails.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { constants, copyFile, mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import type { Outcome } from "./report.ts";

const HERE = import.meta.dirname;
/** The end of a test's title, if a later phase of the port builds what it needs. The maintainer decides that. */
const LATER = /\(phase \d+\)$/;
const USAGE = `Usage: npm test -- [--daemon <program>] [--original] [name...]

  --daemon <program>   the daemon to test. Without it: target/debug/paseo-daemon
  --original           only run the original, as a check of the tests themselves
  name                 run only the test files with this in their path`;

/**
 * A copy of the user's `codex` program, without its settings and sign-in. The program itself is in the folder that holds
 * them, and the sandbox lets nobody read that folder.
 */
async function copyCodex(folder: string): Promise<void> {
  for (const place of (process.env.PATH ?? "").split(path.delimiter)) {
    const program = path.join(place, "codex");
    if (!place || !existsSync(program)) continue;
    await copyFile(await realpath(program), path.join(folder, "codex"), constants.COPYFILE_FICLONE);
    return;
  }
}

/** The result of each test, by file and title. */
async function run(program: string | undefined, folder: string, names: string[]): Promise<Map<string, Outcome>> {
  const file = path.join(folder, `${program ? "daemon" : "original"}.json`);
  const vitest = path.join(HERE, "node_modules", "vitest", "vitest.mjs");
  const { PARITY_DAEMON: _, ...env } = process.env;
  const codex = path.join(folder, "codex");
  // On a Mac, nothing that the tests start can reach the internet, or the user's own Paseo and provider sign-ins.
  const sandbox = process.platform === "darwin" ? [path.join(HERE, "sandbox.mjs"), process.execPath] : [];
  const args = [...sandbox, vitest, "run", "--configLoader=runner", "--reporter=./report.ts", ...names];
  const child = spawn(process.execPath, args, {
    cwd: HERE,
    env: { ...env, PARITY_REPORT: file, ...(existsSync(codex) && { PARITY_CODEX: codex }), ...(program && { PARITY_DAEMON: program }) },
    stdio: ["ignore", "ignore", "pipe"],
  });
  let errors = "";
  child.stderr.on("data", (data) => (errors += data));
  await new Promise((resolve, reject) => child.on("error", reject).on("close", resolve));
  if (!existsSync(file)) throw new Error(`Vitest did not run:\n${errors}`);

  const report = JSON.parse(await readFile(file, "utf8")) as Outcome[];
  const results = new Map(report.map((outcome) => [outcome.test, outcome]));
  if (results.size === 0) throw new Error(`No test ran:\n${errors}`);
  return results;
}

function print(label: string, test: string, why: string[]): void {
  console.log([`  ${label} ${test}`, ...why.map((line) => `       ${line}`)].join("\n"));
}

function report(name: string, results: Map<string, Outcome>, original: boolean): boolean {
  const allFailed = [...results].filter(([, { status }]) => status === "failed");
  // The original has to pass every test.
  const later = original ? [] : allFailed.filter(([test]) => LATER.test(test));
  const failed = allFailed.filter((result) => !later.includes(result));
  const passed = [...results.values()].filter(({ status }) => status === "passed").length;
  const skipped = results.size - passed - allFailed.length;
  console.log(`\n${name}: ${passed} passed, ${failed.length} failed, ${skipped} skipped`);
  for (const [test, { why }] of failed) print("FAIL", test, why);
  for (const [test, { why }] of later) print("FAILS UNTIL A LATER PHASE", test, why);
  return failed.length === 0;
}

async function main(): Promise<void> {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: { daemon: { type: "string" }, original: { type: "boolean", default: false }, help: { type: "boolean" } },
  });
  if (values.help) return console.log(USAGE);
  const usual = path.join(HERE, "..", "..", "target", "debug", "paseo-daemon");
  const program = values.original ? undefined : path.resolve(values.daemon ?? usual);
  if (program && !existsSync(program)) {
    throw new Error(`No daemon at ${program}. Build it with "cargo build --locked -p paseo-daemon".`);
  }
  const folder = await mkdtemp(path.join(os.tmpdir(), "paseo-daemon-tests-results-"));
  try {
    await copyCodex(folder);
    const [original, other] = await Promise.all([
      run(undefined, folder, positionals),
      program ? run(program, folder, positionals) : undefined,
    ]);
    const good = [report("Original", original, true)];
    if (program && other) {
      good.push(report(path.basename(program), other, false));
      const missing = [...original.keys()].filter((test) => !other.has(test));
      for (const test of missing) console.log(`  DID NOT RUN ${test}`);
      good.push(missing.length === 0);
    }
    if (good.includes(false)) process.exitCode = 1;
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
}

try {
  await main();
} catch (error) {
  console.error(error instanceof Error ? error.message : error);
  process.exitCode = 2;
}
