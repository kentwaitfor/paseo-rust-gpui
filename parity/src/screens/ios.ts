/**
 * Pictures of the original iPhone app in the simulator.
 *
 *   npm run screens-ios -- --app <Paseo.app built for the simulator> [--only <name>]
 *
 * The app tries localhost:6767, where an installed Paseo listens, unless it was built with
 * EXPO_PUBLIC_LOCAL_DAEMON=127.0.0.1:47620. This refuses any other build, because the simulator cannot run in the
 * sandbox that the daemon is in.
 *
 * Takes every screen twice, in light and dark, and reports any that differ between the two. Positions
 * of elements are not saved, and screens that need a click are left out.
 */
import { once } from "node:events";
import { connect } from "node:net";
import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs, promisify } from "node:util";
import { captureFolder, originalDaemon } from "../daemon.ts";
import { withoutProviders } from "../programs.ts";
import { World } from "../world.ts";
import { looksSame } from "./image.ts";
import { screens } from "./list.ts";
import { type Seeded, seed } from "./seed.ts";

const PORT = 47_620;
const BUNDLE = "sh.paseo";
/** One simulator, one theme after the other. Two at once overload a Mac with 16 GB of memory. */
const DEVICE = "Paseo parity iPhone";
const DEVICE_TYPE = "com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro";
const RUNTIME = "com.apple.CoreSimulator.SimRuntime.iOS-27-0";
const THEMES = ["light", "dark"] as const;
/** Opening an address can't click, and these screens need a click first. */
const NEEDS_CLICKS = new Set(["changes", "diff", "search"]);

const run = promisify(execFile);
const simctl = async (...args: string[]): Promise<string> =>
  (await run("xcrun", ["simctl", ...args], { maxBuffer: 2 ** 26 })).stdout.trim();

const { values } = parseArgs({ options: { app: { type: "string" }, only: { type: "string" } } });
if (!values.app) {
  console.error("Usage: npm run screens-ios -- --app <Paseo.app> [--only <name>]");
  process.exit(2);
}
const bundle = await readFile(path.join(values.app, "main.jsbundle"));
if (!bundle.includes(`127.0.0.1:${PORT}`)) {
  throw new Error(`Build the app with EXPO_PUBLIC_LOCAL_DAEMON=127.0.0.1:${PORT}. This one would try the installed Paseo.`);
}

async function device(): Promise<string> {
  const { devices } = JSON.parse(await simctl("list", "devices", "--json")) as {
    devices: Record<string, { name: string; udid: string }[]>;
  };
  const found = Object.values(devices).flat().find(({ name }) => name === DEVICE);
  return found?.udid ?? (await simctl("create", DEVICE, DEVICE_TYPE, RUNTIME));
}

/** Writes the app's saved data before its first start, in the format of React Native's AsyncStorage. */
async function prepareStorage(udid: string, firstRun: boolean): Promise<void> {
  const container = await simctl("get_app_container", udid, BUNDLE, "data");
  const folder = path.join(container, "Library", "Application Support", BUNDLE, "RCTAsyncLocalStorage_V1");
  await rm(folder, { recursive: true, force: true });
  await mkdir(folder, { recursive: true });
  const time = "2026-01-01T00:00:00.000Z";
  const endpoint = `127.0.0.1:${PORT}`;
  const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
  const host = {
    serverId: "srv_parity",
    label: "parity-host",
    connections: [connection],
    preferredConnectionId: connection.id,
    createdAt: time,
    updatedAt: time,
  };
  const entries: Record<string, string> = {
    // Paseo's own test switch: no connection beyond the hosts above.
    "@paseo:e2e": "1",
    "@paseo:daemon-registry": JSON.stringify([host]),
    ...(firstRun ? {} : { "@paseo:onboarding": JSON.stringify({ completedAt: time }) }),
  };
  const manifest: Record<string, string | null> = {};
  for (const [key, value] of Object.entries(entries)) {
    // Longer values are kept in a file named after the key.
    if (value.length <= 1024) manifest[key] = value;
    else {
      manifest[key] = null;
      await writeFile(path.join(folder, createHash("md5").update(key).digest("hex")), value);
    }
  }
  await writeFile(path.join(folder, "manifest.json"), JSON.stringify(manifest));
}

async function inUse(port: number): Promise<boolean> {
  const socket = connect(port, "127.0.0.1");
  try {
    await once(socket, "connect");
    return true;
  } catch {
    return false;
  } finally {
    socket.destroy();
  }
}

async function settledPicture(udid: string, file: string): Promise<Buffer> {
  const deadline = Date.now() + 30_000;
  let last: Buffer | undefined;
  let equal = 0;
  while (equal < 3) {
    if (Date.now() > deadline) {
      console.log(`never still: ${path.basename(file)}`);
      break;
    }
    await delay(500);
    await simctl("io", udid, "screenshot", "--type=png", file);
    const picture = await readFile(file);
    equal = last && looksSame(picture, last) ? equal + 1 : 0;
    last = picture;
  }
  return last as Buffer;
}

const output = path.join(import.meta.dirname, "..", "..", "screens", path.basename(captureFolder()));
const chosen = screens.filter(
  ({ name, wideOnly }) => !wideOnly && !NEEDS_CLICKS.has(name) && (!values.only || values.only === name),
);
// A second run would delete the folder that the first one is using.
if (await inUse(PORT)) throw new Error(`Port ${PORT} is in use. Is another run going?`);
const world = await World.create(originalDaemon(), "screens/ios", { PATH: withoutProviders("/usr/bin:/bin") }, PORT);
let different = 0;

async function takeAll(udid: string, theme: string, wanted: typeof chosen, seeded?: Seeded): Promise<void> {
  const folder = path.join(output, `ios-${theme}`);
  await mkdir(folder, { recursive: true });
  for (const screen of wanted) {
    const file = path.join(folder, `${screen.name}.png`);
    const first = await take(udid, screen, file, seeded);
    const again = path.join(folder, `${screen.name}.second.png`);
    if (looksSame(first, await take(udid, screen, again, seeded))) await rm(again);
    else {
      different++;
      console.log(`differs ${theme} ${screen.name}`);
    }
  }
}

async function take(udid: string, screen: (typeof chosen)[number], file: string, seeded?: Seeded): Promise<Buffer> {
  await simctl("terminate", udid, BUNDLE).catch(() => undefined);
  await prepareStorage(udid, screen.firstRun ?? false);
  await simctl("openurl", udid, `paseo://${screen.path(seeded as Seeded)}`);
  await delay(3_000);
  return settledPicture(udid, file);
}

const udid = await device();
await simctl("bootstatus", udid, "-b");
try {
  await simctl("status_bar", udid, "override", "--time", "9:41", "--batteryState", "charged", "--batteryLevel", "100");
  // Otherwise iOS asks before it opens an address in the app.
  await simctl(
    "spawn", udid, "defaults", "write", "com.apple.launchservices.schemeapproval",
    "com.apple.CoreSimulator.CoreSimulatorBridge-->paseo", BUNDLE,
  );
  await simctl("install", udid, values.app);
  const client = await world.connect();
  const both = async (wanted: typeof chosen, seeded?: Seeded): Promise<void> => {
    if (wanted.length === 0) return;
    for (const theme of THEMES) {
      await simctl("ui", udid, "appearance", theme);
      await takeAll(udid, theme, wanted, seeded);
    }
  };
  await both(chosen.filter(({ needs }) => needs === "empty"));
  const full = chosen.filter(({ needs }) => needs === "seeded");
  await both(full, full.length > 0 ? await seed(world, client) : undefined);
  console.log(`${chosen.length * THEMES.length} screens taken twice, ${different} differ`);
} finally {
  await simctl("shutdown", udid).catch(() => undefined);
  await world.dispose();
}
