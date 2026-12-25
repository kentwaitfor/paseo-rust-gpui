// Reads the report of Playwright, and compares the results of two daemons.
import { short } from "./scope.ts";

export interface Outcome {
  status: "passed" | "failed" | "skipped";
  why: string[];
}
/** By `<file> > <title>`. */
export type Results = Map<string, Outcome>;

interface Suite {
  file: string;
  specs?: { title: string; tests: { status: string; results: { error?: { message?: string } }[] }[] }[];
  suites?: Suite[];
}
export interface Report {
  suites: Suite[];
  errors: { message?: string }[];
}

export function read(report: Report): Results {
  const results: Results = new Map();
  const visit = (suite: Suite): void => {
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests) {
        const last = test.results.at(-1);
        const passed = last && (test.status === "expected" || test.status === "flaky");
        const status = passed ? "passed" : test.status === "skipped" ? "skipped" : "failed";
        results.set(`${short(suite.file)} > ${spec.title}`, { status, why: status === "failed" ? why(last?.error?.message) : [] });
      }
    }
    for (const inner of suite.suites ?? []) visit(inner);
  };
  for (const suite of report.suites) visit(suite);
  return results;
}

/** The first lines of an error, without colors. */
function why(message = "It did not run."): string[] {
  const lines = message.replaceAll(/\x1b\[\d+m/g, "").split("\n");
  return lines.filter((line) => line.trim()).slice(0, 4).map((line) => line.trim().slice(0, 300));
}

export interface Verdict {
  /** Failures that count. */
  failed: string[];
  /** Failures that the original has too. They say nothing about the other daemon. */
  both: string[];
  /** Failures of tests that need a later phase. */
  later: string[];
}

export function compare(original: Results, daemon: Results, later: Map<string, number>, phase: number): Verdict {
  const verdict: Verdict = { failed: [], both: [], later: [] };
  // A test that is missing on one side did not run there.
  for (const test of new Set([...original.keys(), ...daemon.keys()])) {
    const status = daemon.get(test)?.status ?? "failed";
    if (status !== "failed") continue;
    if ((later.get(test) ?? 0) > phase) verdict.later.push(test);
    else if (original.get(test)?.status === "passed") verdict.failed.push(test);
    else verdict.both.push(test);
  }
  return verdict;
}
