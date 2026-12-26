/**
 * Measures the desktop app: start time, memory, frames while an answer streams in, and typing.
 *
 *   npm run app-speed -- --app <path to the Paseo program>
 *
 * The app gets a profile and a home of its own and a test daemon, so an installed Paseo isn't touched.
 * Unlike the screenshots, it draws with the graphics card. Leave its window in front and the machine idle.
 */
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { type Browser, chromium, type Page } from "playwright";
import {
  createAgent, gapsOf, QUIET_MS, type Sample, summaryOf, typeInPage, usage, WORD_EVERY_MS, WORDS,
} from "./app-speed-parts.ts";
import { captureFolder, originalDaemon } from "./daemon.ts";
import { withoutProviders } from "./programs.ts";
import { continueInSandbox } from "./sandbox.ts";
import { seed } from "./screens/seed.ts";
import { machine, save } from "./speed-parts.ts";
import { World } from "./world.ts";

const PORT = 47_630;
const DEBUG_PORT = PORT + 100;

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
  return {
    ...gapsOf(frames),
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
      ...(await typeInPage(app.page)),
    };
  } finally {
    await close(app);
  }
}

const repeats = Number(values.repeats);
const { loadBefore } = machine();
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

const summary = summaryOf(samples);
console.table(summary);
const settings = { repeats, WORDS, WORD_EVERY_MS };
const file = path.join(RESULTS, `${path.basename(captureFolder())}-app.json`);
await save(file, { machine: { ...machine(), loadBefore }, settings, summary, samples });
