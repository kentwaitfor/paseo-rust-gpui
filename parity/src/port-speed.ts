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
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import {
  createAgent, gapsOf, QUIET_MS, type Sample, type Summary, summaryOf, TYPED, typingOf, usage, WORD_EVERY_MS, WORDS,
} from "./app-speed-parts.ts";
import { captureFolder, originalDaemon } from "./daemon.ts";
import { withoutProviders } from "./programs.ts";
import { continueInSandbox } from "./sandbox.ts";
import { seed } from "./screens/seed.ts";
import { machine, save } from "./speed-parts.ts";
import { World } from "./world.ts";

const PORT = 47_640;
const ANSWER_MS = 20_000;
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

/** The app answers each wish with one line. `clients/paseo-ui/src/measure.rs` lists them. */
class App {
  readonly process: ChildProcess;
  readonly startedAt = Date.now();
  readonly #lines: AsyncIterator<string>;

  constructor(world: World) {
    const home = path.join(world.root, "port-home");
    // On Linux they lead to the screen.
    const screen = ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "XAUTHORITY"];
    this.process = spawn(executable, [], {
      stdio: ["pipe", "pipe", "inherit"],
      env: {
        ...Object.fromEntries(screen.flatMap((name) => (process.env[name] ? [[name, process.env[name]]] : []))),
        PATH: withoutProviders("/usr/bin:/bin"),
        HOME: home,
        LANG: "en_US.UTF-8",
        TZ: "UTC",
        PASEO_APP_DATA: path.join(home, "app"),
        PASEO_LOCAL_DAEMON: `127.0.0.1:${PORT}`,
      },
    });
    this.#lines = createInterface({ input: this.process.stdout! })[Symbol.asyncIterator]();
  }

  async hear<Answer>(name: string): Promise<Answer> {
    const line = await Promise.race([this.#lines.next(), delay(ANSWER_MS, undefined, { ref: false })]);
    const answer = line && !line.done ? JSON.parse(line.value) : {};
    if (answer.behind) throw new Error("The window was not in front all the time, so its frames mean nothing");
    if (!(name in answer)) throw new Error(`The app did not tell when it was ${name}: ${JSON.stringify(line)}`);
    return answer[name] as Answer;
  }

  ask<Answer>(wish: string, name: string): Promise<Answer> {
    this.process.stdin!.write(`${wish}\n`);
    return this.hear(name);
  }

  usage = () => usage(this.process.pid as number);

  async close(): Promise<void> {
    if (this.process.exitCode !== null || this.process.signalCode !== null) return;
    const exited = once(this.process, "exit");
    this.process.kill("SIGTERM");
    await exited;
  }
}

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
  const app = new App(world);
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
    const frames = await app.ask<number[]>("stop", "frames");
    const after = await app.usage();
    await app.ask("wait assistant-message", "shown");
    const typed = await app.ask<number[]>(`type ${TYPED}`, "typed");
    return {
      firstPaintMs: paintedAt - app.startedAt,
      listShownMs: listShownAt - app.startedAt,
      idleMemoryMb: idle.memoryMb,
      processes: idle.processes,
      ...gapsOf(frames),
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
