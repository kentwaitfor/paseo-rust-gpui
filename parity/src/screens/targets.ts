import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { type Browser, type BrowserContext, chromium, type Page } from "playwright";
import { withoutProviders } from "../programs.ts";
import { BROWSER_KEEPS_AWAY } from "../sandbox.ts";
import type { World } from "../world.ts";

export type Theme = "light" | "dark";

/** An open app. Each screen gets a page that remembers nothing from the one before. */
export interface OpenApp {
  origin: string;
  newPage(theme: Theme): Promise<Page>;
  close(): Promise<void>;
}

/**
 * Without a graphics card, pictures of the terminal's WebGL canvas come out blank. This makes Paseo
 * use its own fallback, which draws the terminal as page text.
 */
const NO_WEBGL = "--disable-3d-apis";
const WIDE = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 844 };

/** The web interface that the daemon itself serves, in Chromium. */
export async function openWeb(world: World, size: "wide" | "phone"): Promise<OpenApp> {
  const browser = await chromium.launch({ args: [NO_WEBGL, BROWSER_KEEPS_AWAY] });
  return {
    origin: `http://127.0.0.1:${world.daemon.port}`,
    newPage: async (colorScheme) => {
      const context = await browser.newContext({
        viewport: size === "wide" ? WIDE : PHONE,
        deviceScaleFactor: 2,
        colorScheme,
        timezoneId: "UTC",
        locale: "en-US",
        ...(size === "phone" ? { isMobile: true, hasTouch: true } : {}),
      });
      return context.newPage();
    },
    close: () => browser.close(),
  };
}

/** The released desktop app, with a profile of its own and its built-in daemon turned off. */
export async function openDesktop(world: World, executable: string): Promise<OpenApp> {
  const profile = path.join(world.root, "desktop-profile");
  const home = path.join(world.root, "desktop-home");
  await mkdir(profile);
  await mkdir(home);
  await writeFile(
    path.join(profile, "desktop-settings.json"),
    JSON.stringify({
      version: 1,
      settings: {
        releaseChannel: "stable",
        // An unknown word here means automatic updates, which could reach the installed app.
        updates: { mode: "off" },
        daemon: { manageBuiltInDaemon: false },
      },
      migrations: { legacyRendererSettingsImported: true, daemonStopOnQuitDefaultApplied: true },
    }),
  );
  const debugPort = world.daemon.port + 100;
  // The app is in a sandbox on a Mac and runs as root in the container. Chromium cannot start its own in either.
  const args = [`--remote-debugging-port=${debugPort}`, "--no-sandbox"];
  const linux = process.platform === "linux";
  const app = spawn(
    linux ? "xvfb-run" : executable,
    linux
      ? // The container has no graphics card.
        ["-a", "--server-args=-screen 0 3200x2000x24", executable, "--disable-gpu", "--ozone-platform=x11", ...args]
      : args,
    {
      detached: true,
      stdio: "ignore",
      env: {
        PATH: withoutProviders("/usr/bin:/bin"),
        HOME: home,
        LANG: "en_US.UTF-8",
        TZ: "UTC",
        PASEO_HOME: path.join(home, ".paseo"),
        PASEO_ELECTRON_USER_DATA_DIR: profile,
        // The app refuses these as arguments, but passes them on from here.
        // The mock keychain keeps it away from the entry an installed Paseo uses on a Mac.
        // Without --disable-gpu, two pictures of one screen differ by invisible shades.
        PASEO_ELECTRON_FLAGS: `--disable-gpu --use-mock-keychain ${NO_WEBGL}`,
      },
    },
  );
  try {
    const browser = await attach(debugPort, app);
    const context = browser.contexts()[0] as BrowserContext;
    const page = context.pages()[0] ?? (await context.waitForEvent("page"));
    // Leaving while the app is still opening its own first page would cancel both.
    await page.waitForURL("paseo://app/welcome");
    const devtools = await context.newCDPSession(page);
    return {
      origin: "paseo://app",
      newPage: async (colorScheme) => {
        // As sharp as the web pictures, whatever display is attached. Playwright's own call has no scale.
        await devtools.send("Emulation.setDeviceMetricsOverride", { ...WIDE, deviceScaleFactor: 2, mobile: false });
        await page.emulateMedia({ colorScheme });
        // One page serves every screen. Its saved copy of the agents would show up on the next one.
        await devtools.send("Storage.clearDataForOrigin", { origin: "paseo://app", storageTypes: "all" });
        return page;
      },
      close: async () => {
        await browser.close();
        await stop(app);
      },
    };
  } catch (error) {
    await stop(app);
    throw error;
  }
}

async function attach(port: number, app: ChildProcess): Promise<Browser> {
  const deadline = Date.now() + 30_000;
  for (;;) {
    try {
      return await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
    } catch (error) {
      if (app.exitCode !== null || Date.now() > deadline) throw error;
      await delay(250);
    }
  }
}

async function stop(app: ChildProcess): Promise<void> {
  if (!app.pid || app.exitCode !== null) return;
  const exited = once(app, "exit");
  process.kill(-app.pid, "SIGTERM");
  await exited;
}
