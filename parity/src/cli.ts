import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import { unexplained } from "./allowances.ts";
import { compare, describe } from "./compare.ts";
import { captureFolder, type DaemonProgram, originalDaemon } from "./daemon.ts";
import { normalize, type Normalized } from "./normalize.ts";
import { record, type Recording } from "./record.ts";
import { type Scenario, scenarios } from "./scenarios/index.ts";
import { git } from "./world.ts";

const CAPTURES = captureFolder();
const AT_ONCE = 4;
const USAGE = `Usage:
  npm run capture -- [scenario...]                    record the original twice and save it
  npm run check -- [--daemon <program>] [--runs <n>] [scenario...]
                                                      compare a daemon with the saved recordings

Without --daemon, check runs the original again. Name scenarios by their start, such as 03.`;

type Outcome = { scenario: string; problem?: string };

async function capture(scenario: Scenario): Promise<string | undefined> {
  const first = await record(originalDaemon(), scenario, "capture-1");
  const second = await record(originalDaemon(), scenario, "capture-2");
  const expected = normalize(first);
  const differences = compare(expected, normalize(second));
  if (differences.length > 0) {
    return `the original differs from itself, nothing saved\n${describe(differences)}`;
  }
  const folder = path.join(CAPTURES, scenario.name);
  await rm(folder, { recursive: true, force: true });
  await mkdir(folder, { recursive: true });
  await writeFile(path.join(folder, "recording-1.json"), printRecording(first));
  await writeFile(path.join(folder, "recording-2.json"), printRecording(second));
  await writeFile(path.join(folder, "expected.json"), `${JSON.stringify(expected, null, 1)}\n`);
  return undefined;
}

async function check(program: DaemonProgram, scenario: Scenario): Promise<string | undefined> {
  const saved = async (folder: string) =>
    JSON.parse(await readFile(path.join(folder, scenario.name, "expected.json"), "utf8")) as Normalized;
  const other = captureFolder(process.platform === "darwin" ? "linux" : "darwin");
  const got = normalize(await record(program, scenario, "check"));
  const differences = unexplained(await saved(CAPTURES), got, await saved(other));
  if (differences.length === 0) return undefined;
  return `${differences.length} differences\n${describe(differences)}`;
}

/** One message per line, so a change in a recording is readable in a diff. The machine's name is left out. */
function printRecording({ places, frames, state }: Recording): string {
  const lines = frames.map((frame) => JSON.stringify(frame)).join(",\n");
  const text = `{"places":${JSON.stringify(places)},\n"state":${JSON.stringify(state)},\n"frames":[\n${lines}\n]}\n`;
  return text.replaceAll(/"hostname":"[^"]*"/g, '"hostname":"recorder"');
}

async function runAll(
  chosen: Scenario[],
  run: (scenario: Scenario) => Promise<string | undefined>,
): Promise<Outcome[]> {
  const waiting = [...chosen];
  const outcomes: Outcome[] = [];
  const worker = async (): Promise<void> => {
    for (let scenario = waiting.shift(); scenario; scenario = waiting.shift()) {
      const problem = await run(scenario).catch((error: Error) => `did not finish: ${error.message}`);
      outcomes.push({ scenario: scenario.name, problem });
      console.log(`${problem ? "FAIL" : "ok  "} ${scenario.name}${problem ? `: ${problem}` : ""}`);
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, worker));
  return outcomes;
}

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { daemon: { type: "string" }, runs: { type: "string", default: "1" } },
});
const [command, ...names] = positionals;
const chosen = scenarios.filter(
  ({ name }) => names.length === 0 || names.some((wanted) => name.startsWith(wanted)),
);
const runs = Number(values.runs);
const usable =
  (command === "check" && Number.isInteger(runs) && runs > 0) || (command === "capture" && runs === 1);
if (!usable || chosen.length === 0) {
  console.error(USAGE);
  process.exit(2);
}

const program = values.daemon
  ? { name: values.daemon, command: path.resolve(values.daemon), args: [], cwd: process.cwd() }
  : originalDaemon();
const outcomes: Outcome[] = [];
for (let run = 1; run <= runs; run++) {
  if (runs > 1) console.log(`Run ${run} of ${runs}`);
  outcomes.push(
    ...(await runAll(chosen, (scenario) =>
      command === "capture" ? capture(scenario) : check(program, scenario),
    )),
  );
}
const failed = outcomes.filter(({ problem }) => problem).length;
if (command === "capture" && failed === 0) {
  const versions = {
    daemon: originalDaemon().name,
    node: process.version,
    git: await git(process.cwd(), "--version"),
    platform: `${os.platform()} ${os.arch()}`,
  };
  await writeFile(path.join(CAPTURES, "versions.json"), `${JSON.stringify(versions, null, 2)}\n`);
}
console.log(`${outcomes.length - failed} of ${outcomes.length} scenario runs match`);
process.exit(failed > 0 ? 1 : 0);
