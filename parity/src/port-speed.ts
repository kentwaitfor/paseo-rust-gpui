/**
 * Measures the port's desktop app as `app-speed.ts` measures the original: start time, memory, frames while an answer
 * streams in, and typing. Then it compares both, if the original was measured on the same kind of processor.
 *
 *   cd clients && cargo build --release -p paseo-app --features paseo-ui/measure
 *   npm run port-speed -- --app <path to clients/target/release/paseo-app> [--repeats 7]
 *
 * The app gets a folder of its own and a test daemon, which is the original for both apps. Leave its window in front
 * and the machine idle.
 */
import { readFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import {
  createAgent, drawingOf, gapsOf, QUIET_MS, type Sample, type Summary, summaryOf, TYPED, typingOf, usage, WORD_EVERY_MS, WORDS,
} from "./app-speed-parts.ts";
import { captureFolder, originalDaemon } from "./daemon.ts";
import { App } from "./port-app.ts";
import { withoutProviders } from "./programs.ts";
import { continueInSandbox } from "./sandbox.ts";
import { seed } from "./screens/seed.ts";
import { machine, save } from "./speed-parts.ts";
import { World } from "./world.ts";

const PORT = 47_640;
const RESULTS = path.join(import.meta.dirname, "..", "speed");
continueInSandbox(RESULTS);

const { values } = parseArgs({
  options: { app: { type: "string" }, repeats: { type: "string", default: "7" } },
});
if (!values.app) {
  console.error("Usage: npm run port-speed -- --app <path to the port's app> [--repeats 7]");
  process.exit(2);
}
const executable = path.resolve(values.app);

/** With the mouse, because an app has no address bar. */
async function openAgent(app: App, agentId: string): Promise<void> {
  await app.ask("click sidebar-workspace-row", "clicked");
  await app.ask(`click workspace-tab-agent_${agentId}`, "clicked");
  await app.ask("wait message-input-root", "shown");
  await app.ask("press secondary-l", "pressed");
  await delay(1_000);
}

async function measure(world: World, client: DaemonClient, workspaceId: string, repeat: number): Promise<Sample> {
  const title = `Speed agent ${repeat}`;
  const agentId = await createAgent(client, world, workspaceId, title);
  const app = new App(executable, world);
  try {
    const paintedAt = await app.hear<number>("painted");
    const listShownAt = await app.ask<number>("wait sidebar-workspace-row", "shown");
    await delay(QUIET_MS);
    const idle = await app.usage();
    await openAgent(app, agentId);
    const before = await app.usage();
    await app.ask("frames", "counts");
    await client.sendMessage(agentId, "Write a lot");
    await client.waitForFinish(agentId, 60_000);
    const frames = await app.stop();
    const after = await app.usage();
    await app.ask("wait assistant-message", "shown");
    const typed = await app.ask<number[]>(`type ${TYPED}`, "typed");
    return {
      firstPaintMs: paintedAt - app.startedAt,
      listShownMs: listShownAt - app.startedAt,
      idleMemoryMb: idle.memoryMb,
      processes: idle.processes,
      ...gapsOf(frames.map(([began]) => began)),
      ...drawingOf(frames),
      streamCpuMs: after.cpuMs - before.cpuMs,
      memoryAfterStreamMb: after.memoryMb,
      ...typingOf(typed),
    };
  } finally {
    await app.close();
  }
}

/** Every value but the number of frames is better if it is lower. The slowest run of the original is still good. */
function compare(port: Summary, original: Summary): boolean {
  const names = Object.keys(port).filter((name) => name !== "frames" && name !== "processes");
  const rows = names.map((name) => {
    const [own, limit] = [port[name]!.median, original[name]?.max];
    const verdict = limit === undefined ? "not measured" : own <= limit ? "good" : "TOO HIGH";
    return [name, { port: own, original: original[name]?.median, limit, verdict }] as const;
  });
  console.table(Object.fromEntries(rows));
  return rows.every(([, { verdict }]) => verdict !== "TOO HIGH");
}

const repeats = Number(values.repeats);
const { loadBefore } = machine();
const samples: Sample[] = [];
const world = await World.create(originalDaemon(), "port-speed", { PATH: withoutProviders("/usr/bin:/bin") }, PORT);
try {
  const client = await world.connect();
  const { workspaceId } = await seed(world, client);
  // The first start is not measured, because the app and the system keep something from it.
  for (let repeat = 0; repeat <= repeats; repeat++) {
    const sample = await measure(world, client, workspaceId, repeat);
    if (repeat > 0) samples.push(sample);
    console.log(repeat > 0 ? `Repeat ${repeat} of ${repeats} done` : "Ready");
  }
} finally {
  await world.dispose();
}

const summary = summaryOf(samples);
console.table(summary);
const own = { ...machine(), loadBefore };
await save(path.join(RESULTS, `port-${process.platform}-app.json`), {
  machine: own,
  settings: { repeats, WORDS, WORD_EVERY_MS },
  summary,
  samples,
});
const measured = await readFile(path.join(RESULTS, `${path.basename(captureFolder())}-app.json`), "utf8").catch(() => null);
const original = measured === null ? null : JSON.parse(measured);
if (original?.machine.processor !== own.processor) {
  console.log("The original was not measured on such a processor, so there is nothing to compare with.");
} else if (!compare(summary, original.summary)) {
  process.exitCode = 1;
}
