// Takes the place of the program of a code host, such as GitHub's `gh`. It reaches nothing: a test writes down the answers
// in a folder with the name of the program, which is the first argument. A question without an answer fails, and all
// questions are written down.
import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import path from "node:path";
import type { HostAnswer } from "../support/host-program-stand-in.ts";

const [folder = "", ...args] = process.argv.slice(2);
const calls = path.join(folder, "calls.jsonl");
const before = existsSync(calls) ? readFileSync(calls, "utf8").split("\n").slice(0, -1) : [];
const lines = before.map((line) => (JSON.parse(line) as { args: string[] }).args.join(" "));
appendFileSync(calls, `${JSON.stringify({ args, host: process.env.GH_HOST ?? null })}\n`);

const file = path.join(folder, "answers.json");
const answers: HostAnswer[] = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];
const line = args.join(" ");
const answer = answers.findLast(
  ({ to, after }) => line.startsWith(to) && (after === undefined || lines.some((line) => line.startsWith(after))),
);
if (!answer || answer.fails !== undefined) {
  console.error(answer?.fails ?? `The tests have no answer to: ${path.basename(folder)} ${line}`);
  process.exit(1);
}
if (answer.runs !== undefined) execFileSync("/bin/sh", ["-ec", answer.runs], { stdio: ["ignore", 2, 2] });
if (answer.text !== undefined) console.log(answer.text);
if (answer.json !== undefined) console.log(JSON.stringify(answer.json));
