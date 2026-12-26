// Runs Paseo's browser tests with the original daemon and with another one, and lists what fails.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, realpath, symlink, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import { withoutProviders } from "../src/programs.ts";
import { PASEO } from "./prepare.ts";
import { compare, read, type Report, type Results } from "./results.ts";
import { filesOf, laterTests } from "./scope.ts";

const HERE = import.meta.dirname;
const REPOSITORY = path.join(HERE, "..", "..");
const INSTALLED = path.join(HERE, "..", "node_modules", "@getpaseo");
const USAGE = `Usage: npm test -- [--phase <number>] [--daemon <program>] [--original] [--paseo <folder>] [--workers <number>] [name...]

  --phase <number>     the phase whose tests run. 3 if nothing is said
  --daemon <program>   the daemon to test. Without it: target/debug/paseo-daemon
  --original           only run the original, as a check of the tests themselves
  --paseo <folder>     a copy of Paseo's source that prepare.ts made elsewhere
  --workers <number>   how many test files run at a time. 3 if nothing is said
  name                 run only these files, whatever their phase: composer-focus`;

/** The providers that would start a real program, or fetch one with `npx`. */
const REAL_PROVIDERS = ["claude", "codex", "copilot", "opencode", "pi", "omp", "antigravity", "mistral-vibe", "muse"];
/** The providers whose program has a stand-in without a model. Only a Mac's sandbox makes sure that the real one never starts. */
const STAND_INS = process.platform === "darwin" ? ["codex", "opencode"] : [];

interface Run {
  paseo: string;
  workers: string;
  names: string[];
  /** Everything that the run writes. */
  folder: string;
}

/** The programs that a daemon may find. The user's own `claude` and `codex` are not among them. */
async function programs(folder: string): Promise<string> {
  const bin = path.join(folder, "bin");
  await mkdir(bin);
  for (const name of ["node", "npm", "npx"]) {
    await symlink(await realpath(path.join(path.dirname(process.execPath), name)), path.join(bin, name));
  }
  for (const name of STAND_INS) {
    const standIn = path.join(HERE, "..", "daemon-tests", "stand-ins", `${name}.ts`);
    await writeFile(path.join(bin, name), `#!/bin/sh\nexec "${process.execPath}" "${standIn}" "$@"\n`, { mode: 0o755 });
  }
  return [bin, withoutProviders("/usr/bin:/bin:/usr/sbin:/sbin")].join(path.delimiter);
}

async function run(name: string, daemon: string[], { paseo, workers, names, folder }: Run): Promise<Results> {
  const own = path.join(folder, name);
  await mkdir(path.join(own, "home"), { recursive: true });
  const report = path.join(own, "report.json");
  const playwright = path.join(paseo, "node_modules", "@playwright", "test", "cli.js");
  // On a Mac, nothing that the tests start can reach the internet, or the user's own Paseo and provider sign-ins.
  const sandbox = process.platform === "darwin" ? [process.execPath, path.join(HERE, "..", "daemon-tests", "sandbox.mjs")] : [];
  const files = names.map((file) => `/${file}\\.spec\\.ts$`);
  const options = ["--project=browser", "--reporter=list,json", "--trace=off", `--output=${path.join(own, "results")}`];
  // The sandbox refuses the providers' programs in the PATH that it is started with. That is the user's, so the stand-ins work.
  const found = `PATH=${await programs(own)}`;
  const [program = "", ...rest] = [...sandbox, "/usr/bin/env", found, process.execPath, playwright, "test", ...options, ...files];
  const child = spawn(program, rest, {
    cwd: path.join(paseo, "packages", "app"),
    env: {
      PATH: process.env.PATH,
      HOME: path.join(own, "home"),
      // Some tests compare paths with those of the daemon, which have no links.
      TMPDIR: await realpath(os.tmpdir()),
      LANG: "en_US.UTF-8",
      PLAYWRIGHT_BROWSERS_PATH: process.env.PLAYWRIGHT_BROWSERS_PATH ?? browsers(),
      PLAYWRIGHT_JSON_OUTPUT_NAME: report,
      E2E_WEB_DIST_DIR: "packages/app/dist",
      E2E_WORKERS: workers,
      SUITE_DAEMON: JSON.stringify(daemon),
      SUITE_PROVIDERS_OFF: REAL_PROVIDERS.filter((id) => !STAND_INS.includes(id)).join(","),
      SUITE_CLI: path.join(INSTALLED, "cli", "dist", "index.js"),
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "test",
      GIT_AUTHOR_EMAIL: "test@example.com",
      GIT_COMMITTER_NAME: "test",
      GIT_COMMITTER_EMAIL: "test@example.com",
    },
    stdio: ["ignore", "inherit", "inherit"],
  });
  await new Promise((resolve, reject) => child.on("error", reject).on("close", resolve));
  if (!existsSync(report)) throw new Error("Playwright did not run.");
  const written = JSON.parse(await readFile(report, "utf8")) as Report;
  for (const { message } of written.errors) console.error(message);
  const results = read(written);
  if (results.size === 0) throw new Error("No test ran.");
  return results;
}

/** Where Playwright keeps its browsers, because the tests get another home folder. */
function browsers(): string {
  const cache = process.platform === "darwin" ? path.join("Library", "Caches") : ".cache";
  return path.join(os.homedir(), cache, "ms-playwright");
}

function print(name: string, results: Results): void {
  const count = (status: string): number => [...results.values()].filter((outcome) => outcome.status === status).length;
  console.log(`\n${name}: ${count("passed")} passed, ${count("failed")} failed, ${count("skipped")} skipped`);
}

function list(title: string, tests: string[], results: Results): void {
  if (tests.length === 0) return;
  console.log(`\n${title}: ${tests.length}`);
  for (const test of tests) console.log([`  ${test}`, ...(results.get(test)?.why ?? ["It did not run."]).map((line) => `      ${line}`)].join("\n"));
}

async function main(): Promise<void> {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      phase: { type: "string", default: "3" },
      daemon: { type: "string" },
      original: { type: "boolean", default: false },
      paseo: { type: "string", default: PASEO },
      workers: { type: "string", default: "3" },
      help: { type: "boolean" },
    },
  });
  if (values.help) return console.log(USAGE);
  const paseo = path.resolve(values.paseo);
  if (!existsSync(path.join(paseo, "packages", "app", "dist", "index.html"))) {
    throw new Error(`There is no built Paseo in ${paseo}. Run this first: npm run prepare-paseo`);
  }
  const daemon = path.resolve(values.daemon ?? path.join(REPOSITORY, "target", "debug", "paseo-daemon"));
  if (!values.original && !existsSync(daemon)) throw new Error(`There is no daemon at ${daemon}`);
  const phase = Number(values.phase);
  const names = positionals.length > 0 ? positionals : filesOf(phase);
  if (names.length === 0) throw new Error(`No browser test belongs to phase ${values.phase}.`);

  const folder = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-browser-tests-"));
  const all = { paseo, workers: values.workers, names, folder };
  const supervisor = path.join(INSTALLED, "server", "dist", "scripts", "supervisor-entrypoint.js");
  const original = await run("original", [process.execPath, supervisor], all);
  print("Original", original);
  if (values.original) {
    const failed = [...original].filter(([, { status }]) => status === "failed").map(([test]) => test);
    list("Fail", failed, original);
    process.exitCode = failed.length > 0 ? 1 : 0;
  } else {
    const other = await run("daemon", [daemon], all);
    print("Daemon", other);
    const { failed, both, later } = compare(original, other, laterTests(), phase);
    list("Fail until a later phase", later, other);
    list("Fail on the original too", both, other);
    list("FAIL", failed, other);
    process.exitCode = failed.length > 0 ? 1 : 0;
  }
  console.log(`\nPictures and reports: ${folder}`);
}

await main();
