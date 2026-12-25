// Takes the place of GitHub's `gh`. It reaches nothing: a test writes down the answers in a folder, which is the first
// argument. A question without an answer fails, and all questions are written down.
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import path from "node:path";
import type { GhAnswer } from "../support/gh-stand-in.ts";

const [folder = "", ...args] = process.argv.slice(2);
appendFileSync(path.join(folder, "calls.jsonl"), `${JSON.stringify({ args, host: process.env.GH_HOST ?? null })}\n`);

const file = path.join(folder, "answers.json");
const answers: GhAnswer[] = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : [];
const line = args.join(" ");
const answer = answers.findLast(({ to }) => line.startsWith(to));
if (!answer || answer.fails !== undefined) {
  console.error(answer?.fails ?? `The tests have no answer to: gh ${line}`);
  process.exit(1);
}
if (answer.json !== undefined) console.log(JSON.stringify(answer.json));
