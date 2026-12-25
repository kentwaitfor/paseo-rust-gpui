// Which browser tests a phase of the port has to pass, from docs/scope.
import { readFileSync } from "node:fs";
import path from "node:path";

const SCOPE = path.join(import.meta.dirname, "..", "..", "docs", "scope");
const FOLDER = "packages/app/e2e/browser/";

function table(file: string): string[][] {
  const lines = readFileSync(path.join(SCOPE, file), "utf8").trimEnd().split("\n");
  return lines.slice(1).map((line) => line.split("\t"));
}

/** `agent-tabs` for `packages/app/e2e/browser/agent-tabs.spec.ts`. */
export function short(file: string): string {
  return path.basename(file, ".spec.ts");
}

/** The test files that decide this phase. */
export function filesOf(phase: number): string[] {
  const rows = table("scope.tsv").filter(([file, daemon, , how]) => file!.startsWith(FOLDER) && daemon === String(phase) && how !== "live");
  return rows.map(([file]) => short(file!));
}

/** The phase of each single test that needs a later one than its file. The key is `<file> > <title>`. */
export function laterTests(): Map<string, number> {
  const rows = table("later-tests.tsv").filter(([file]) => file!.startsWith(FOLDER));
  return new Map(rows.map(([file, title, phase]) => [`${short(file!)} > ${title}`, Number(phase)]));
}
