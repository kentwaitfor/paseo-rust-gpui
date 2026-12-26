// Runs Paseo's web app and ours beside each other, both with the same daemon, and does the same things in both. Needs
// Linux, Xvfb and xdotool, `npm ci` in parity, and `cargo build -p paseo-app` in clients. No window opens on the user's
// screen.

import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { World } from "../../parity/src/world.ts";
import { BROWSER_KEEPS_AWAY } from "../../parity/src/sandbox.ts";

const { chromium } = await import(import.meta.resolve("../../parity/node_modules/playwright/index.mjs"));

const SCALE = 2;
const APP = path.join(import.meta.dirname, "../target/debug/paseo-app");

type Size = { width: number; height: number };

export class SideBySide {
  /** Paseo's web app. */
  readonly page;
  readonly #folder: string;
  readonly #display: string;
  readonly #window: string;
  readonly #undo: (() => unknown)[];
  readonly places: Record<string, unknown> = {};

  private constructor(page: any, folder: string, display: string, window: string, undo: (() => unknown)[]) {
    this.page = page;
    this.#folder = folder;
    this.#display = display;
    this.#window = window;
    this.#undo = undo;
  }

  /**
   * Opens a workspace in both, or none. Pictures go into the folder. Ours finds the daemon by itself, unless it already
   * `knows` it, as one that wants a password has to be.
   */
  static async open(
    world: World,
    workspace: string | null,
    folder: string,
    size: Size,
    knows = false,
  ): Promise<SideBySide> {
    await mkdir(folder, { recursive: true });
    const undo: (() => unknown)[] = [];
    try {
      const browser = await chromium.launch({ args: ["--disable-3d-apis", BROWSER_KEEPS_AWAY] });
      undo.push(() => browser.close());
      const page = await browser.newPage({ viewport: size, deviceScaleFactor: SCALE });
      const endpoint = `127.0.0.1:${world.daemon.port}`;
      await page.addInitScript(remember, [JSON.stringify([knownHost(endpoint)]), CREATED]);

      // A screen that nobody sees, under a number that is free.
      const screen = `${size.width * SCALE}x${size.height * SCALE}x24`;
      const server = spawn("Xvfb", ["-displayfd", "1", "-screen", "0", screen], { stdio: ["ignore", "pipe", "ignore"] });
      undo.push(() => server.kill());
      const [number] = await once(server.stdout, "data", { signal: AbortSignal.timeout(10_000) });
      const display = `:${String(number).trim()}`;

      const data = path.join(world.root, "app-data");
      await mkdir(data);
      if (workspace !== null) {
        const last = JSON.stringify({ serverId: "srv_parity", workspaceId: workspace });
        await writeFile(path.join(data, "paseo:last-workspace-route-selection.json"), last);
      }
      if (knows) {
        await writeFile(path.join(data, "@paseo:daemon-registry.json"), JSON.stringify([knownHost(endpoint)]));
      }
      const own = { PASEO_LOCAL_DAEMON: endpoint, PASEO_APP_DATA: data, GPUI_X11_SCALE_FACTOR: String(SCALE) };
      const env = { ...process.env, DISPLAY: display, WAYLAND_DISPLAY: "", ...own };
      const app = spawn(APP, [], { stdio: "ignore", env });
      undo.push(() => app.kill());

      await page.goto(`http://${endpoint}/${workspace === null ? "" : `h/srv_parity/workspace/${workspace}`}`);
      await page.getByTestId("sidebar-add-project").first().waitFor({ timeout: 20_000 });
      await delay(4_000);
      const window = run(display, "xdotool", "search", "--name", "Paseo").trim().split("\n").at(-1) as string;
      run(display, "xdotool", "windowmove", window, "0", "0", "windowfocus", window);
      await page.evaluate(actAsDesktop);
      const both = new SideBySide(page, folder, display, window, undo);
      await both.resize(size);
      return both;
    } catch (error) {
      for (const step of undo.reverse()) await step();
      throw error;
    }
  }

  async close(): Promise<void> {
    await writeFile(path.join(this.#folder, "places.json"), JSON.stringify(this.places, null, 1));
    for (const step of this.#undo.reverse()) await step();
  }

  /** Runs a program on the screen of our app. */
  ours(program: string, ...args: string[]): string {
    return run(this.#display, program, ...args);
  }

  async resize(size: Size): Promise<void> {
    await this.page.setViewportSize(size);
    this.ours("xdotool", "windowsize", this.#window, String(size.width * SCALE), String(size.height * SCALE));
    await delay(1_000);
  }

  /** Saves a picture of both, and where the original has the elements that the selector finds. */
  async look(name: string, selector: string): Promise<void> {
    await delay(1_500);
    await this.page.screenshot({ path: path.join(this.#folder, `${name}-original.png`) });
    this.ours("import", "-window", "root", path.join(this.#folder, `${name}-ours.png`));
    this.places[name] = await this.page.evaluate(
      (selector: string) =>
        [...document.querySelectorAll(selector)].map((element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return [element.getAttribute("data-testid") ?? element.getAttribute("role"), x, y, width, height];
        }),
      selector,
    );
  }

  /** Moves the mouse in both to where the original has something, the first of that name or the last (-1). */
  async point(id: string, at: 0 | -1 = 0): Promise<{ x: number; y: number }> {
    const box = await this.page.getByTestId(id).filter({ visible: true }).nth(at).boundingBox();
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    await this.page.mouse.move(x, y);
    this.ours("xdotool", "mousemove", String(Math.round(x * SCALE)), String(Math.round(y * SCALE)));
    await delay(100);
    return { x, y };
  }

  async click(id: string, button: "left" | "right" = "left", at: 0 | -1 = 0): Promise<void> {
    const { x, y } = await this.point(id, at);
    await this.page.mouse.click(x, y, { button });
    this.ours("xdotool", "click", button === "left" ? "1" : "3");
    await delay(300);
  }

  /** Drags the first thing of this name to this far from the end of the last one of another. */
  async drag(id: string, to: string, end: number): Promise<void> {
    const from = await this.point(id);
    const box = await this.page.getByTestId(to).filter({ visible: true }).nth(-1).boundingBox();
    const [x, y] = [box.x + box.width - end, box.y + box.height / 2];
    await this.page.mouse.down();
    this.ours("xdotool", "mousedown", "1");
    for (const part of [0.1, 0.5, 1]) {
      const [left, top] = [from.x + (x - from.x) * part, from.y + (y - from.y) * part];
      await this.page.mouse.move(left, top, { steps: 5 });
      this.ours("xdotool", "mousemove", String(Math.round(left * SCALE)), String(Math.round(top * SCALE)));
      await delay(200);
    }
  }

  async drop(): Promise<void> {
    await this.page.mouse.up();
    this.ours("xdotool", "mouseup", "1");
    await delay(300);
  }

  async type(text: string): Promise<void> {
    await this.page.keyboard.type(text);
    this.ours("xdotool", "type", text);
  }

  /** A key has another name for each of them. */
  async press(original: string, ours: string): Promise<void> {
    await this.page.keyboard.press(original);
    this.ours("xdotool", "key", ours);
    await delay(300);
  }
}

function run(display: string, program: string, ...args: string[]): string {
  const { status, stdout, stderr } = spawnSync(program, args, { encoding: "utf8", env: { ...process.env, DISPLAY: display } });
  if (status !== 0) throw new Error(`${program} ${args.join(" ")}: ${stderr}`);
  return stdout;
}

/**
 * Our app is Paseo's desktop app, which shows more than its web app if the daemon is on the same computer. This has what
 * its menus ask for. In full screen it draws no buttons for the window, which are not in our pictures either.
 */
function actAsDesktop(): void {
  const daemon = { serverId: "srv_parity", status: "running", home: "" };
  const files = { id: "file-manager", label: "Files", kind: "file-manager", icon: { kind: "symbol", name: "folder" } };
  const invoke = async (command: string) => {
    if (command === "desktop_daemon_status") return daemon;
    throw new Error(`No stand-in for ${command}`);
  };
  const editor = { listTargets: async () => [files], openTarget: async () => {} };
  const screen = { isFullscreen: async () => true, onResized: () => () => {} };
  const bridge = { platform: "linux", invoke, editor, window: { getCurrentWindow: () => screen } };
  Object.assign(window, { paseoDesktop: bridge });
}

const CREATED = "2026-01-01T00:00:00.000Z";

/** How an app keeps the daemon that it knows. */
function knownHost(endpoint: string) {
  const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
  return {
    serverId: "srv_parity",
    label: "parity-host",
    connections: [connection],
    preferredConnectionId: connection.id,
    createdAt: CREATED,
    updatedAt: CREATED,
  };
}

/** Runs in the page before the app: it knows the daemon and has seen the introduction. */
function remember([hosts, completedAt]: [string, string]): void {
  localStorage.setItem("@paseo:daemon-registry", hosts);
  localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt }));
}
