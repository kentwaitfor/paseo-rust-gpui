// Writes the result of each test to the file in PARITY_REPORT, for run.ts. Vitest's own JSON report leaves out the
// expected and received values, and the reason when a test ran out of time.
import { writeFileSync } from "node:fs";
import path from "node:path";
import type { Reporter, TestModule } from "vitest/node";

export interface Outcome {
  test: string;
  status: string;
  why: string[];
}

interface Failure {
  message: string;
  expected?: unknown;
  actual?: unknown;
}

const LONGEST = 600;

function explain({ message, expected, actual }: Failure): string[] {
  const shown = (label: string, value: unknown) => {
    const text = typeof value === "string" ? value : (JSON.stringify(value) ?? String(value));
    const line = text.replace(/\s+/g, " ");
    return `${label} ${line.length > LONGEST ? `${line.slice(0, LONGEST)}…` : line}`;
  };
  const [first] = message.split("\n");
  if (expected === undefined && actual === undefined) return [first];
  return [first, shown("expected:", expected), shown("received:", actual)];
}

function outcomes(module: TestModule): Outcome[] {
  const file = path.relative(path.join(import.meta.dirname, "tests"), module.moduleId);
  // A file that cannot be loaded has no tests, but it must not pass for that.
  const broken = [...module.errors(), ...[...module.children.allSuites()].flatMap((suite) => suite.errors())];
  const results = broken.length > 0 ? [{ test: file, status: "failed", why: broken.flatMap(explain) }] : [];
  for (const test of module.children.allTests()) {
    const { state, errors = [] } = test.result();
    results.push({ test: `${file} > ${test.fullName}`, status: state, why: errors.flatMap(explain) });
  }
  return results;
}

export default class ParityReporter implements Reporter {
  onTestRunEnd(modules: readonly TestModule[]): void {
    const file = process.env.PARITY_REPORT;
    if (!file) throw new Error("PARITY_REPORT must name the file for the report");
    writeFileSync(file, JSON.stringify(modules.flatMap(outcomes)));
  }
}
