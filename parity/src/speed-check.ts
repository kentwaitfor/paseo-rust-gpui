/** Checks the measuring against a program that knows what it used. Linux only. README.md says how to start it. */
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { test } from "node:test";
import { createMeter } from "./usage.ts";

const MB = 2 ** 20;
const HELD_MB = 400;
const CHILD_MB = 300;

/** Holds memory, and lets a child use memory and processor time and end early. */
const PROGRAM = `
const { spawnSync } = require("node:child_process");
const helpers =
  "globalThis.used = () => { const { user, system } = process.cpuUsage(); return (user + system) / 1000; };" +
  "globalThis.burn = (untilMs) => { while (used() < untilMs); };";
eval(helpers);
// Once before the measurement, so that what Node loads for this is not counted as memory held.
spawnSync(process.execPath, ["-e", ""]);
burn(used() + 200);
process.stdin.once("data", () => {
  const from = used();
  globalThis.held = Buffer.alloc(${HELD_MB} * ${MB}, 1);
  const child = spawnSync(process.execPath, ["-e", helpers +
    "const held = Buffer.alloc(${CHILD_MB} * ${MB}, 1); burn(1500);" +
    "setTimeout(() => console.log(used(), held.length), 500)"]);
  const childMs = Number(child.stdout.toString().split(" ")[0]);
  burn(used() + 1500);
  console.log(used() - from + childMs);
});
console.log("ready");
`;

const near = (actual: number, expected: number, what: string) =>
  assert.ok(Math.abs(actual / expected - 1) < 0.02, `${what}: measured ${actual}, expected ${expected}`);

const options = { skip: process.platform !== "linux", timeout: 30_000 };

test("counts memory and processor time, also of a child that ended", options, async () => {
  const program = { name: "known", command: process.execPath, args: ["-e", PROGRAM], cwd: process.cwd() };
  const meter = createMeter(program, `usage-test-${process.pid}`);
  try {
    const { command, args, cwd } = meter.program;
    const child = spawn(command, args, { cwd, stdio: ["pipe", "pipe", "inherit"] });
    await once(child.stdout, "data");
    const before = await meter.usage(child.pid ?? 0);
    const peak = meter.watchPeak();
    child.stdin.write("go\n");
    const [reported] = await once(child.stdout, "data");
    const after = await meter.usage(child.pid ?? 0);
    const highest = peak() ?? 0;
    near(after.cpuMs - before.cpuMs, Number(reported), "processor time");
    near(after.memoryMb - before.memoryMb, HELD_MB, "memory held");
    assert.ok(highest > HELD_MB + CHILD_MB, `highest memory missed the child: ${highest}`);
    assert.equal(after.processes, 1);
    assert.equal(meter.running()?.length, 1);
  } finally {
    await meter.close();
  }
});
