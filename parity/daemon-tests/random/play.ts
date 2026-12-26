// Plays series of actions on Paseo and on the daemon in PARITY_DAEMON. crates/paseo-daemon/tests/random.rs makes them up
// and writes each one as a line of JSON. The answer is a line too: what was different after which action, or null.
import "../support/own-environment.ts";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { type Action, Side } from "./side.ts";
import { differences } from "./masks.ts";

/** Much of what an action causes comes later. The two only have to agree in the end. */
const PATIENCE_MS = Number(process.env.PARITY_PATIENCE ?? 10_000);

async function play(actions: Action[]): Promise<{ after: number; differences: string[] } | null> {
  const sides = await Promise.all([Side.start(true), Side.start(Boolean(process.env.PARITY_ITSELF))]);
  try {
    for (const [index, action] of actions.entries()) {
      const [original, port] = await Promise.all(sides.map((side) => side.act(action)));
      const found = differences(original, port, "/reply").concat(await unlike(sides));
      if (found.length > 0) return { after: index, differences: found };
    }
    return null;
  } finally {
    await Promise.all(sides.map((side) => side.close()));
  }
}

async function unlike(sides: Side[]): Promise<string[]> {
  const until = Date.now() + PATIENCE_MS;
  for (;;) {
    const isLate = Date.now() > until;
    const quiet = await Promise.all(sides.map((side) => side.isQuiet()));
    if (!isLate && quiet.includes(false)) {
      await delay(20);
      continue;
    }
    const [original, port] = await Promise.all(sides.map((side) => side.state()));
    const found = differences(original, port);
    if (found.length === 0 || isLate) return found;
    await delay(50);
  }
}

for await (const line of createInterface({ input: process.stdin })) {
  let answer: unknown;
  try {
    answer = await play(JSON.parse(line) as Action[]);
  } catch (error) {
    answer = { failed: (error as Error).stack };
  }
  process.stdout.write(`${JSON.stringify(answer)}\n`);
}
