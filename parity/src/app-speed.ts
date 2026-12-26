/**
 * Measures the desktop app: start time, memory, and frames while an answer streams in.
 *
 *   npm run app-speed -- --app <path to the Paseo program>
 *
 * The app gets a profile and a home of its own and a test daemon, so an installed Paseo isn't touched.
 * Unlike the screenshots, it draws with the graphics card. Leave its window in front and the machine idle.
 */
import { type ChildProcess, execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs, promisify } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { type Browser, chromium, type Page } from "playwright";
import { captureFolder, originalDaemon } from "./daemon.ts";
import { withoutProviders } from "./programs.ts";
import { continueInSandbox } from "./sandbox.ts";
import { seed } from "./screens/seed.ts";
import { World } from "./world.ts";

const PORT = 47_630;
const DEBUG_PORT = PORT + 100;
const QUIET_MS = 5_000;
const WORDS = 1_500;
const WORD_EVERY_MS = 5;
const LONG_REPLY = Array.from({ length: WORDS }, (_, at) => `word${at}${at % 60 === 59 ? "\n\n" : ""}`).join(" ");

type Sample = Record<string, number>;

interface App {
  process: ChildProcess;
  browser: Browser;
  page: Page;
  startedAt: number;
}

const { values } = parseArgs({
  options: { app: { type: "string" }, repeats: { type: "string", default: "7" } },
});
if (!values.app) {
  console.error("Usage: npm run app-speed -- --app <path to the Paseo program> [--repeats 7]");
  process.exit(2);
}
const executable = values.app;
const RESULTS = path.join(import.meta.dirname, "..", "speed");
continueInSandbox(RESULTS);

async function launch(world: World): Promise<App> {
  const home = path.join(world.root, "desktop-home");
  const startedAt = Date.now();
  // Chromium cannot start its own sandbox inside the one that this runs in.
  const app = spawn(executable, [`--remote-debugging-port=${DEBUG_PORT}`, "--no-sandbox"], {
    detached: true,
    stdio: "ignore",
    env: {
      PATH: withoutProviders("/usr/bin:/bin"),
      HOME: home,
      LANG: "en_US.UTF-8",
      TZ: "UTC",
      PASEO_HOME: path.join(home, ".paseo"),
      PASEO_ELECTRON_USER_DATA_DIR: path.join(world.root, "desktop-profile"),
      // Keeps the app away from the keychain entry an installed Paseo uses.
      PASEO_ELECTRON_FLAGS: "--use-mock-keychain",
    },
  });
  const deadline = Date.now() + 30_000;
  for (;;) {
    try {
      const browser = await chromium.connectOverCDP(`http://127.0.0.1:${DEBUG_PORT}`);
      const context = browser.contexts()[0];
      if (!context) throw new Error("The app has no page");
      return { process: app, browser, page: context.pages()[0] ?? (await context.waitForEvent("page")), startedAt };
    } catch (error) {
      if (app.exitCode !== null || Date.now() > deadline) {
        await stop(app);
        throw error;
      }
      await delay(20);
    }
  }
}

async function stop(app: ChildProcess): Promise<void> {
  if (!app.pid || app.exitCode !== null) return;
  const exited = once(app, "exit");
  process.kill(-app.pid, "SIGTERM");
  await exited;
}

async function close(app: App): Promise<void> {
  await app.browser.close();
  await stop(app.process);
}

/** A profile that already knows the test daemon, with updates and the built-in daemon off. */
async function prepareProfile(world: World): Promise<void> {
  const profile = path.join(world.root, "desktop-profile");
  await mkdir(profile);
  await mkdir(path.join(world.root, "desktop-home"));
  await writeFile(
    path.join(profile, "desktop-settings.json"),
    JSON.stringify({
      version: 1,
      settings: {
        releaseChannel: "stable",
        updates: { mode: "off" },
        daemon: { manageBuiltInDaemon: false },
      },
      migrations: { legacyRendererSettingsImported: true, daemonStopOnQuitDefaultApplied: true },
    }),
  );
  const app = await launch(world);
  try {
    await app.page.waitForURL("paseo://app/welcome");
    await app.page.evaluate((endpoint) => {
      const time = "2026-01-01T00:00:00.000Z";
      const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
      const host = {
        serverId: "srv_parity",
        label: "parity-host",
        connections: [connection],
        preferredConnectionId: connection.id,
        createdAt: time,
        updatedAt: time,
      };
      localStorage.setItem("@paseo:daemon-registry", JSON.stringify([host]));
      localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
    }, `127.0.0.1:${PORT}`);
    await app.page.goto("paseo://app/");
    await workspaceShown(app.page);
    // Chromium writes the storage to disk a little later.
    await delay(QUIET_MS);
  } finally {
    await close(app);
  }
}

const workspaceShown = (page: Page) =>
  page.locator('[data-testid^="sidebar-workspace-row"]').filter({ visible: true }).first().waitFor({ timeout: 20_000 });

/** Memory as Activity Monitor shows it, which counts shared memory once, and processor time. */
async function usage(root: number): Promise<{ memoryMb: number; cpuMs: number; processes: number }> {
  const run = promisify(execFile);
  const [{ stdout: ps }, { stdout: top }] = await Promise.all([
    run("ps", ["-axo", "pid=,ppid=,time="]),
    run("top", ["-l", "1", "-stats", "pid,mem"], { maxBuffer: 2 ** 24 }),
  ]);
  const rows = ps.trim().split("\n").map((line) => line.trim().split(/\s+/) as [string, string, string]);
  const tree = new Set([String(root)]);
  for (let size = 0; size !== tree.size; ) {
    size = tree.size;
    for (const [pid, parent] of rows) if (tree.has(parent)) tree.add(pid);
  }
  let memoryMb = 0;
  let found = 0;
  for (const [, pid = "", size, unit] of top.matchAll(/^(\d+)\*?\s+(\d+)([KMGB])/gm)) {
    if (!tree.has(pid)) continue;
    found += 1;
    memoryMb += Number(size) * ({ B: 2 ** -20, K: 2 ** -10, M: 1, G: 2 ** 10 }[unit as "B" | "K" | "M" | "G"]);
  }
  if (found < 2) throw new Error("The app's memory could not be read");
  const cpuMs = rows
    .filter(([pid]) => tree.has(pid))
    .reduce((sum, [, , time]) => sum + time.split(":").reduce((all, part) => all * 60 + Number(part), 0) * 1000, 0);
  return { memoryMb, cpuMs, processes: found };
}

function percentile(all: number[], share: number): number {
  const sorted = [...all].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? Number.NaN;
}

async function createAgent(client: DaemonClient, world: World, workspaceId: string): Promise<string> {
  const { id } = await client.createAgent({
    provider: "mock",
    cwd: world.repo,
    workspaceId,
    title: "Speed agent",
    modeId: "load-test",
    model: "e2e-fast-stream",
    providerOptions: { mockStreamingAssistantResponse: LONG_REPLY, mockStreamingAssistantIntervalMs: WORD_EVERY_MS },
  });
  return id;
}

/** Gaps between frames in the page while a long answer arrives. */
async function streamFrames(app: App, client: DaemonClient, agentId: string): Promise<Sample> {
  const { page } = app;
  await page.goto(`paseo://app/h/srv_parity/agent/${agentId}`);
  await page.getByTestId("message-input-root").filter({ visible: true }).first().waitFor();
  await delay(1_000);
  await page.evaluate(() => {
    const frames: number[] = [];
    Object.assign(window, { speedFrames: frames });
    const next = (time: number): void => {
      frames.push(time);
      requestAnimationFrame(next);
    };
    requestAnimationFrame(next);
  });
  const before = await usage(app.process.pid as number);
  await client.sendMessage(agentId, "Write a lot");
  await client.waitForFinish(agentId, 60_000);
  const frames = await page.evaluate(() => (window as unknown as { speedFrames: number[] }).speedFrames);
  const visible = await page.evaluate(() => document.visibilityState);
  const after = await usage(app.process.pid as number);
  await page.getByText(`word${WORDS - 1}`).filter({ visible: true }).first().waitFor();
  if (visible !== "visible") throw new Error("The window was hidden, so its frames mean nothing");
  const gaps = frames.slice(1).map((time, at) => time - (frames[at] as number));
  return {
    frames: gaps.length,
    frameP50Ms: percentile(gaps, 0.5),
    frameP95Ms: percentile(gaps, 0.95),
    frameWorstMs: Math.max(...gaps),
    streamCpuMs: after.cpuMs - before.cpuMs,
    memoryAfterStreamMb: after.memoryMb,
  };
}

async function measure(world: World, client: DaemonClient, workspaceId: string): Promise<Sample> {
  const agentId = await createAgent(client, world, workspaceId);
  const app = await launch(world);
  try {
    await workspaceShown(app.page);
    const listShownMs = Date.now() - app.startedAt;
    const paintedAt = await app.page.evaluate(() => {
      const paint = performance.getEntriesByName("first-contentful-paint")[0];
      return paint ? performance.timeOrigin + paint.startTime : Number.NaN;
    });
    await delay(QUIET_MS);
    const idle = await usage(app.process.pid as number);
    return {
      firstPaintMs: paintedAt - app.startedAt,
      listShownMs,
      idleMemoryMb: idle.memoryMb,
      processes: idle.processes,
      ...(await streamFrames(app, client, agentId)),
    };
  } finally {
    await close(app);
  }
}

const repeats = Number(values.repeats);
const loadBefore = os.loadavg()[0] ?? 0;
const samples: Sample[] = [];
const world = await World.create(originalDaemon(), "app-speed", { PATH: withoutProviders("/usr/bin:/bin") }, PORT);
try {
  const client = await world.connect();
  const { workspaceId } = await seed(world, client);
  await prepareProfile(world);
  for (let repeat = 1; repeat <= repeats; repeat++) {
    samples.push(await measure(world, client, workspaceId));
    console.log(`Repeat ${repeat} of ${repeats} done`);
  }
} finally {
  await world.dispose();
}

const round = (value: number): number => Math.round(value * 100) / 100;
const summary = Object.fromEntries(
  Object.keys(samples[0] ?? {}).map((name) => {
    const all = samples.map((sample) => sample[name] ?? Number.NaN);
    return [name, { median: round(percentile(all, 0.5)), min: round(Math.min(...all)), max: round(Math.max(...all)) }];
  }),
);
console.table(summary);
const machine = {
  processor: os.cpus()[0]?.model,
  memoryGb: os.totalmem() / 2 ** 30,
  system: `${os.platform()} ${os.release()} ${os.arch()}`,
  loadBefore: round(loadBefore),
};
const file = path.join(RESULTS, `${path.basename(captureFolder())}-app.json`);
await writeFile(file, `${JSON.stringify({ machine, settings: { repeats, WORDS, WORD_EVERY_MS }, summary, samples }, null, 1)}\n`);
