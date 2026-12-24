// Compares the Rust crate with the original's own validator, message by message.
//
//   node src/differential.ts [--per-kind 20] [--seed 1 --seed 8]
//
// Every kind of message is made several times, both valid and damaged. The two sides have to agree
// on whether a message is accepted, on how it is refused, and on what it means once read.

import { spawnSync } from "node:child_process";
import { isDeepStrictEqual, parseArgs } from "node:util";
import { safeParseSkippingUnknownVariants } from "@getpaseo/protocol/validation/unknown-variants";
import type { Json, Node } from "./ir.ts";
import { ROOTS, buildIr } from "./load.ts";
import { Sampler } from "./samples.ts";

const { values: options } = parseArgs({
  options: {
    "per-kind": { type: "string", default: "20" },
    // Seed 8 makes a web address that the original's validator throws on.
    seed: { type: "string", multiple: true, default: ["1", "8"] },
  },
});
const perKind = Number(options["per-kind"]);
const ir = await buildIr();

type Root = keyof typeof ROOTS;
const samples: { seed: string; root: Root; kind: string; damaged: boolean; json: string }[] = [];

/** The messages inside a session frame, so that each of the hundreds of kinds gets its turn. */
function kindsOf(root: Root, sampler: Sampler): { kind: string; make: () => Json }[] {
  const node = ir.nodes[ir.roots[root]] as Node & { t: "tagged" };
  if (node.t !== "tagged") return [{ kind: root, make: () => sampler.value(ir.roots[root]) }];
  return node.options.flatMap((option) => {
    const frame = ir.nodes[option.node] as Node & { t: "obj" };
    const inner = frame.fields.find((field) => field.key === "message");
    const message = inner && (ir.nodes[inner.node] as Node & { t: "tagged" });
    if (message?.t !== "tagged") {
      return [{ kind: String(option.values[0]), make: () => sampler.value(option.node) }];
    }
    return message.options.map((kind) => ({
      kind: String(kind.values[0]),
      make: () => ({ type: "session", message: sampler.value(kind.node, 1) }) as Json,
    }));
  });
}

const kinds = new Set<string>();
for (const seed of options.seed) {
  const sampler = new Sampler(ir, Number(seed));
  for (const root of Object.keys(ROOTS) as Root[]) {
    for (const { kind, make } of kindsOf(root, sampler)) {
      kinds.add(`${root} ${kind}`);
      for (let i = 0; i < perKind; i += 1) {
        const message = make();
        samples.push({ seed, root, kind, damaged: false, json: JSON.stringify(message) });
        const damaged = sampler.damage(sampler.random() < 0.3 ? sampler.damage(message) : message);
        samples.push({ seed, root, kind, damaged: true, json: JSON.stringify(damaged) });
      }
    }
  }
}

const run = spawnSync("cargo", ["run", "--quiet", "-p", "paseo-protocol", "--example", "check_lines"], {
  cwd: new URL("../../../", import.meta.url).pathname,
  input: samples.map((sample) => `${sample.root}\t${sample.json}\n`).join(""),
  maxBuffer: 2 ** 31 - 1,
  encoding: "utf8",
  stdio: ["pipe", "pipe", "inherit"],
});
if (run.status !== 0) throw new Error("The Rust side did not finish");
const answers = run.stdout.trimEnd().split("\n");
if (answers.length !== samples.length) throw new Error(`${answers.length} answers to ${samples.length} messages`);

/**
 * `new Date()` also takes numbers, null and loose text such as "7". The daemon only ever sends ISO
 * dates, so the crate accepts nothing else.
 */
function hasLooseDate(json: string): boolean {
  const { message } = JSON.parse(json) as { message?: { type?: string; payload?: { timestamp?: unknown } } };
  return message?.type === "activity_log" && !/^\d{4}-/.test(String(message.payload?.timestamp));
}

/**
 * For a malformed web address, the original's validator throws where it should refuse. That counts
 * as a refusal, so the port has to refuse the message too. Any other exception stops the run.
 */
function read(root: Root, json: string) {
  const message = JSON.parse(json) as unknown;
  try {
    return { ...safeParseSkippingUnknownVariants(ROOTS[root] as never, message), threw: false };
  } catch (error) {
    if ((error as { code?: unknown }).code !== "ERR_INVALID_URL") throw error;
    return { success: false as const, unknownVariant: null, error: { issues: [String(error)] }, threw: true };
  }
}

const totals = { accepted: 0, skippedItems: 0, unknown: 0, invalid: 0, threw: 0 };
const problems: string[] = [];
samples.forEach((sample, i) => {
  if (hasLooseDate(sample.json)) return;
  const original = read(sample.root, sample.json);
  const expected = original.success ? "ok" : original.unknownVariant ? "unknown" : "invalid";
  const [verdict, detail, written] = answers[i].split("\t");
  let problem: string | undefined;
  if (verdict !== expected) {
    problem = `the original says ${expected}, the port says ${verdict} (${detail})`;
    if (!original.success) problem += `\n  ${JSON.stringify(original.error.issues).slice(0, 400)}`;
  } else if (original.success) {
    const again = read(sample.root, written);
    if (!again.success) problem = `the original refuses what the port wrote: ${written.slice(0, 600)}`;
    else if (!isDeepStrictEqual(again.data, original.data)) problem = `the meaning changed: ${written.slice(0, 600)}`;
    else if (Number(detail) !== original.skipped.length) problem = `skipped ${detail}, not ${original.skipped.length}`;
  }
  if (problem) {
    problems.push(
      `${sample.root} ${sample.kind}: ${problem}\n  seed ${sample.seed}, message ${sample.json.slice(0, 600)}`,
    );
  }
  else if (original.success) {
    totals.accepted += 1;
    if (original.skipped.length > 0) totals.skippedItems += 1;
  } else {
    totals[expected === "unknown" ? "unknown" : "invalid"] += 1;
    if (original.threw) totals.threw += 1;
  }
});

const refusedValid = samples.filter((s, i) => !s.damaged && !answers[i].startsWith("ok")).length;
console.log(`${samples.length} messages of ${kinds.size} kinds, seeds ${options.seed.join(", ")}:`, totals);
console.log(`${refusedValid} of the messages made to be valid were refused.`);
if (problems.length > 0) {
  // One of each sort is enough to act on.
  const sorts = new Map(problems.map((problem) => [problem.slice(0, 90), problem]));
  console.log(`${problems.length} disagreements of ${sorts.size} sorts:\n\n${[...sorts.values()].join("\n\n")}`);
  process.exitCode = 1;
}
