// Runs the tests on the original daemon and on another one, and lists every test that fails.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const HERE = import.meta.dirname;
/** The end of a test's title, if a later phase of the port builds what it needs. The maintainer decides that. */
const LATER = /\(phase \d+\)$/;
const USAGE = `Usage: npm test -- [--daemon <program>] [--original] [name...]

  --daemon <program>   the daemon to test. Without it: target/debug/paseo-daemon
  --original           only run the original, as a check of the tests themselves
  name                 run only the test files with this in their path`;

interface Outcome {
  status: string;
  why: string;
}

interface Report {
  testResults: {
    name: string;
    message: string;
    assertionResults: { fullName: string; status: string; failureMessages: string[] }[];
  }[];
}

/** The result of each test, by file and title. */
async function run(program: string | undefined, folder: string, names: string[]): Promise<Map<string, Outcome>> {
  const file = path.join(folder, `${program ? "daemon" : "original"}.json`);
  const vitest = path.join(HERE, "node_modules", "vitest", "vitest.mjs");
  const { PARITY_DAEMON: _, ...env } = process.env;
  // On a Mac, nothing that the tests start can reach the internet, or the user's own Paseo and provider sign-ins.
  const sandbox = process.platform === "darwin" ? [path.join(HERE, "sandbox.mjs"), process.execPath] : [];
  const args = [...sandbox, vitest, "run", "--configLoader=runner", "--reporter=json", `--outputFile=${file}`, ...names];
  const child = spawn(process.execPath, args, {
    cwd: HERE,
    env: program ? { ...env, PARITY_DAEMON: program } : env,
    stdio: ["ignore", "ignore", "pipe"],
  });
  let errors = "";
  child.stderr.on("data", (data) => (errors += data));
  await new Promise((resolve, reject) => child.on("error", reject).on("close", resolve));
  if (!existsSync(file)) throw new Error(`Vitest did not run:\n${errors}`);

  const results = new Map<string, Outcome>();
  const report = JSON.parse(await readFile(file, "utf8")) as Report;
  for (const { name, message, assertionResults } of report.testResults) {
    const shown = path.relative(path.join(HERE, "tests"), name);
    // A file that cannot be loaded has no tests, but it must not pass for that.
    if (assertionResults.length === 0) results.set(shown, { status: "failed", why: message });
    for (const { fullName, status, failureMessages } of assertionResults) {
      results.set(`${shown} > ${fullName}`, { status, why: failureMessages[0] ?? "" });
    }
  }
  if (results.size === 0) throw new Error(`No test ran:\n${errors}`);
  return results;
}

function report(name: string, results: Map<string, Outcome>, original: boolean): boolean {
  const allFailed = [...results].filter(([, { status }]) => status === "failed");
  // The original has to pass every test.
  const later = original ? [] : allFailed.filter(([test]) => LATER.test(test));
  const failed = allFailed.filter((result) => !later.includes(result));
  const passed = [...results.values()].filter(({ status }) => status === "passed").length;
  const skipped = results.size - passed - allFailed.length;
  console.log(`\n${name}: ${passed} passed, ${failed.length} failed, ${skipped} skipped`);
  for (const [test, { why }] of failed) console.log(`  FAIL ${test}\n       ${why.split("\n")[0]}`);
  for (const [test, { why }] of later) console.log(`  FAILS UNTIL A LATER PHASE ${test}\n       ${why.split("\n")[0]}`);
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
