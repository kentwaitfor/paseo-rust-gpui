// Draws the terminals of a workspace in Paseo's web app and in ours, both with the original daemon, and saves the
// pictures side by side. Needs Linux, Xvfb and xdotool, `npm ci` in parity, and `cargo build -p paseo-app` in clients.
//
//   node terminal-tabs.ts <folder for the pictures> [--only <name>]
//
// No window opens on the user's screen, and Paseo finds no real provider.

import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { BROWSER_KEEPS_AWAY } from "../../parity/src/sandbox.ts";
import { World } from "../../parity/src/world.ts";

const { chromium } = await import(import.meta.resolve("../../parity/node_modules/playwright/index.mjs"));

const { positionals, values } = parseArgs({ allowPositionals: true, options: { only: { type: "string" } } });
const [folder] = positionals;
if (!folder) throw new Error("Usage: node terminal-tabs.ts <folder> [--only <name>]");
await mkdir(folder, { recursive: true });

const [WIDTH, HEIGHT, SCALE] = [1200, 800, 2];
/** Of a screen of its own. Another one may be in use by somebody else. */
let display = "";
const APP = path.join(import.meta.dirname, "../target/debug/paseo-app");
/** The keys that X calls something else. */
const KEYS: Record<string, string> = { Backspace: "BackSpace", Enter: "Return" };
/** The space behind the last button in the header. */
const HEADER_END = 12;
/** The height of a row for a tunnel in the menu of the scripts. */
const TUNNEL = 19;
const COLORS = "for i in 0 1 2 3 4 5 6 7; do printf \"\\033[3${i}mcolor $i \\033[9${i}mbright\\033[0m \"; done; echo";

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "terminal-tabs", env);
const undo: (() => unknown)[] = [() => world.dispose()];
try {
  const client = await world.connect();
  const scripts = {
    web: { type: "service", command: "exec python3 -m http.server --bind 127.0.0.1 $PASEO_PORT" },
    broken: { type: "service", command: "exec sleep 1000" },
    fails: { command: "exit 3" },
    "a script whose name has no room in the menu": { command: "true" },
  };
  await writeFile(path.join(world.repo, "paseo.json"), JSON.stringify({ scripts }));
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const terminal = async (name: string, script: string): Promise<string> => {
    const made = await client.createTerminal(world.repo, name, undefined, {
      workspaceId: workspace.id,
      command: "/bin/sh",
      args: ["-c", script],
    });
    if (!made.terminal) throw new Error(`${name} did not open: ${made.error}`);
    return made.terminal.id;
  };
  const ids = [
    await terminal("Tests", `${COLORS}; printf '\\033[1mbold\\033[0m \\033[4munderlined\\033[0m\\nSee https://paseo.sh/docs, please.\\n$ '; exec sleep 1000`),
    await terminal("A name that is longer than its tab", "trap 'stty size' WINCH; while :; do read -r line; echo \"got $line\"; done"),
  ];

  const browser = await chromium.launch({ args: ["--disable-3d-apis", BROWSER_KEEPS_AWAY] });
  undo.push(() => browser.close());
  const page = await browser.newPage({ viewport: { width: WIDTH, height: HEIGHT }, deviceScaleFactor: SCALE });
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  await page.addInitScript(remember, endpoint);

  display = await screen();
  const data = path.join(world.root, "app-data");
  await mkdir(data);
  const last = JSON.stringify({ serverId: "srv_parity", workspaceId: workspace.id });
  await writeFile(path.join(data, "paseo:last-workspace-route-selection.json"), last);
  spawnOn(APP, [], { PASEO_LOCAL_DAEMON: endpoint, PASEO_APP_DATA: data, GPUI_X11_SCALE_FACTOR: String(SCALE) });

  const look = async (name: string): Promise<void> => {
    if (values.only && values.only !== name) return;
    await delay(1_500);
    await page.screenshot({ path: path.join(folder, `${name}-original.png`) });
    x("import", "-window", "root", path.join(folder, `${name}-ours.png`));
  };
  const both = async (step: (page: any) => Promise<unknown>, ...ours: string[]): Promise<void> => {
    await step(page);
    x("xdotool", ...ours);
  };

  await page.goto(`http://${endpoint}/h/srv_parity/workspace/${workspace.id}`);
  await page.getByTestId("terminal-surface").first().waitFor({ timeout: 20_000 });
  await delay(4_000);
  const window = x("xdotool", "search", "--name", "Paseo").trim().split("\n").at(-1) as string;
  x("xdotool", "windowsize", window, String(WIDTH * SCALE), String(HEIGHT * SCALE), "windowmove", window, "0", "0");
  x("xdotool", "windowfocus", window);
  /** Moves both mice to an element of the original, and presses a button there if one is given. */
  const point = async (testId: string, button?: "left" | "right", [right, down] = [0, 0]): Promise<void> => {
    const { x: left, y: top, width, height } = await page.getByTestId(testId).filter({ visible: true }).first().boundingBox();
    const place: [number, number] = [left + width / 2, top + height / 2];
    const press = button ? ["click", button === "left" ? "1" : "3"] : [];
    const move = () => (button ? page.mouse.click(...place, { button }) : page.mouse.move(...place));
    await both(move, "mousemove", ...[place[0] + right, place[1] + down].map((side) => String(Math.round(side * SCALE))), ...press);
  };
  await look("first");
  await point("workspace-header-menu-trigger");
  await look("header");
  await point("workspace-header-menu-trigger", "left");
  await look("header-menu");
  await point("workspace-header-copy-branch-name", "left");
  await look("header-copied");
  // The tabs are in the order of their ids, so either may be to see first.
  const chip = page.getByTestId(`workspace-tab-terminal_${ids[1]}`);
  const box = await chip.boundingBox();
  const at = [box.x + box.width / 2, box.y + box.height / 2].map((side) => String(Math.round(side * SCALE)));
  await both(() => chip.click(), "mousemove", ...at, "click", "1");
  await look("second");
  const middle = [WIDTH * 0.6, HEIGHT * 0.6];
  await both(() => page.mouse.click(...middle), "mousemove", ...middle.map((side) => String(side * SCALE)), "click", "1");
  await both(() => page.keyboard.type("hello\n"), "type", "world\n");
  await look("typed");
  await point(`workspace-tab-terminal_${ids[0]}`, "left");
  await delay(500);
  const row = page.locator(".xterm-rows > div", { hasText: "See https" });
  const link = await row.last().boundingBox();
  const onLink: [number, number] = [link.x + 100, link.y + link.height / 2];
  await both(() => page.mouse.move(...onLink), "mousemove", ...onLink.map((side) => String(Math.round(side * SCALE))));
  await look("link");
  // Only the desktop app of the original has a menu here, and that is one of the system.
  x("xdotool", "click", "3");
  await look("terminal-menu");
  x("xdotool", "key", "Escape");
  await point(`workspace-tab-terminal_${ids[1]}`, "left");
  const type = (keys: string) => both(() => page.keyboard.press(keys), "key", KEYS[keys] ?? keys);
  const menu = `workspace-tab-context-terminal_${ids[1]}`;
  await point(`workspace-tab-terminal_${ids[0]}`);
  await look("cross");
  await point("workspace-new-tab-button");
  await look("new-tab-tooltip");
  await point("workspace-new-tab-button", "left");
  await look("new-tab-menu");
  await type("Escape");
  await point(`workspace-tab-terminal_${ids[1]}`, "right");
  await look("tab-menu");
  await point(`${menu}-copy-terminal-id`, "left");
  await look("copied");
  await delay(3_000);
  await point(`workspace-tab-terminal_${ids[1]}`, "right");
  await delay(500);
  await point(`${menu}-rename`, "left");
  await look("rename");
  await type("Backspace");
  await type("Enter");
  await look("rename-empty");
  // Return has ended the typing.
  await point(`workspace-tab-rename-modal-terminal-${ids[1]}-input`, "left");
  await both(() => page.keyboard.type("Build"), "type", "Build");
  await look("rename-typed");
  await type("Enter");
  await look("renamed");
  const long = await terminal("Search", "for i in $(seq 200); do echo \"line $i of a long text\"; done; printf '%100s needle\\n' x; exec sleep 1000");
  await page.getByTestId(`workspace-tab-terminal_${long}`).waitFor();
  await point(`workspace-tab-terminal_${long}`, "left");
  await delay(1_000);
  await both(() => page.keyboard.press("Control+f"), "key", "ctrl+f");
  await look("search");
  await both(() => page.keyboard.type("line 19"), "type", "line 19");
  await look("search-found");
  await type("Enter");
  await look("search-next");
  await both(() => page.keyboard.press("Control+a"), "key", "ctrl+a");
  await both(() => page.keyboard.type("nothing"), "type", "nothing");
  await look("search-nothing");
  await both(() => page.keyboard.press("Control+a"), "key", "ctrl+a");
  await both(() => page.keyboard.type("9"), "type", "9");
  await look("search-many");
  await type("Escape");
  await look("search-closed");
  await client.killTerminal(long);
  // It shows what it gets. A narrow window has more keys below a terminal.
  const keys = await terminal("Keys", "stty raw -echo; exec cat -v");
  await page.getByTestId(`workspace-tab-terminal_${keys}`).waitFor();
  await point(`workspace-tab-terminal_${keys}`, "left");
  await delay(1_000);
  for (const width of [390, 310]) {
    x("xdotool", "windowsize", window, String(width * SCALE), String(700 * SCALE));
    await page.setViewportSize({ width, height: 700 });
    await delay(1_000);
    await look(`keys-${width}`);
    for (const key of ["esc", "ctrl", "left", "alt", "shift", "up", "enter", "ctrl"]) await point(`terminal-key-${key}`, "left");
    await both(() => page.keyboard.type("cd"), "type", "cd");
    await point("terminal-key-alt", "left");
    await point("terminal-keyboard-toggle", "left");
    await look(`keys-${width}-pressed`);
    await type("Tab");
    await look(`keys-${width}-tab`);
    await point("terminal-keyboard-toggle", "left");
    await point("terminal-key-alt", "left");
  }
  await client.killTerminal(keys);
  x("xdotool", "windowsize", window, String(1000 * SCALE), String(600 * SCALE));
  await page.setViewportSize({ width: 1000, height: 600 });
  await look("smaller");
  await client.patchDaemonConfig({
    terminalProfiles: [
      { id: "guessed", name: "Guessed by its command", command: "/usr/local/bin/cursor-agent" },
      { id: "chosen", name: "Chosen", command: "sh", icon: "gemini" },
      { id: "unknown", name: "Unknown icon", command: "sh", icon: "nobody" },
      { id: "plain", name: "Without an icon", command: "/bin/sh", args: ["-c", "echo started {{{prompt}}}; exec sleep 1000"] },
    ],
  });
  await delay(500);
  await point("workspace-new-tab-button", "left");
  await look("profiles");
  // The menu of the original has more in it, so its items are in other places.
  await page.getByTestId("workspace-new-tab-menu-terminal-profile:plain").click();
  x("xdotool", "key", "Up", "Return");
  await look("profile-started");
  await client.killTerminal(ids[1]);
  await look("closed");
  // The original has more buttons at the end of its header, so ours is further to the right. It also has a row for a
  // tunnel below each service that runs.
  const button = await page.getByTestId("workspace-scripts-button").boundingBox();
  const right = 1000 - HEADER_END - button.x - button.width;
  const script = (name: string, press?: "left", tunnels = 0) =>
    point(`workspace-scripts-${name}`, press, [right, -tunnels * TUNNEL]);
  await script("button");
  await look("scripts-button");
  await script("button", "left");
  await look("scripts-idle");
  await script("start-web");
  await look("scripts-tooltip");
  for (const name of ["web", "broken", "fails"]) {
    await client.startWorkspaceScript(workspace.id, name);
  }
  await page.getByTestId("workspace-scripts-start-fails").waitFor();
  await delay(12_000);
  await look("scripts-running");
  await script("view-web", "left", 1);
  await look("scripts-view");
  // Both would do it.
  await script("restart-broken");
  x("xdotool", "click", "1");
  await look("scripts-restarted");
  await script("copy-web", "left", 1);
  await look("scripts-copied");
  await script("button", "left");
  await delay(500);
  await script("stop-web", "left", 1);
  await look("scripts-stopped");
  await type("Escape");
  await world.daemon.stop();
  await look("disconnected");
} finally {
  for (const step of undo.reverse()) await step();
}

/** Starts a screen that nobody sees, under a number that is free. */
async function screen(): Promise<string> {
  const size = `${WIDTH * SCALE}x${HEIGHT * SCALE}x24`;
  const server = spawn("Xvfb", ["-displayfd", "1", "-screen", "0", size], { stdio: ["ignore", "pipe", "ignore"] });
  undo.push(() => server.kill());
  const [number] = await once(server.stdout, "data", { signal: AbortSignal.timeout(10_000) });
  return `:${String(number).trim()}`;
}

function spawnOn(program: string, args: string[], more: Record<string, string> = {}): ChildProcess {
  const child = spawn(program, args, { stdio: "ignore", env: { ...process.env, DISPLAY: display, WAYLAND_DISPLAY: "", ...more } });
  undo.push(() => child.kill());
  return child;
}

function x(program: string, ...args: string[]): string {
  const { status, stdout, stderr } = spawnSync(program, args, { encoding: "utf8", env: { ...process.env, DISPLAY: display } });
  if (status !== 0) throw new Error(`${program} ${args.join(" ")}: ${stderr}`);
  return stdout;
}

/** Runs in the page before the app: it knows the daemon and has seen the introduction. */
function remember(endpoint: string): void {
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
}
