// Draws files in the tabs of a workspace in Paseo's web app and in ours, both with the original daemon, and saves the
// pictures side by side. Needs Linux, Xvfb and xdotool, `npm ci` in parity, and `cargo build -p paseo-app` in clients.
//
//   node file-tabs.ts <folder for the pictures>
//
// Always light, because our app does not read its settings yet. No window opens on the user's screen, and Paseo finds no real provider.

import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { cp, mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { openBrowser, resize } from "./original-chat.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node file-tabs.ts <folder>");
await mkdir(folder, { recursive: true });

const [WIDTH, HEIGHT, SCALE] = [1200, 800, 2];
let display = "";
const APP = path.join(import.meta.dirname, "../target/debug/paseo-app");
const PICTURES = path.join(import.meta.dirname, "../paseo-ui/tests/pictures");
const NOTES = `---
name: release-beta
description: Cut a beta release
allowed-tools:
  - Bash
  - Read
---
# Release beta

Some *text* with a [link](src/long.rs:40), \`code\` and a picture:

![wide](wide.png)

- one
- two

\`\`\`rust
fn main() {}
\`\`\`
`;

const LONG = Array.from({ length: 180 }, (_, at) =>
  at % 6 === 0
    ? `/// Number ${at + 1} of the lines.`
    : at % 6 === 5
      ? ""
      : `${" ".repeat(at % 6 === 1 ? 0 : 4)}let value_${at} = "text ${at}".len() + ${at}; // it is ${"long ".repeat(at % 25)}`,
).join("\n");

const FILES = ["long.rs", "notes.md", "missing.txt", "photo.jpg", "src/data.bin", "empty.txt", "page.html"];

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "file-tabs", env);
const undo: (() => unknown)[] = [() => world.dispose()];
try {
  const write = (name: string, content: string | Uint8Array) => writeFile(path.join(world.repo, name), content);
  await mkdir(path.join(world.repo, "src"), { recursive: true });
  await write("notes.md", NOTES);
  await write("long.rs", LONG);
  await write("page.html", "<!doctype html>\n<title>Page</title>\n<h1>Heading</h1>\n");
  await write("empty.txt", "");
  await write("src/data.bin", new Uint8Array(3000).map((_, at) => at % 251));
  await cp(path.join(PICTURES, "photo.jpg"), path.join(world.repo, "photo.jpg"));
  await cp(path.join(PICTURES, "photo.jpg"), path.join(world.repo, "wide.png"));
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const layout = kept(`srv_parity:${workspace.id}`);

  const browser = await openBrowser({ ignoreDefaultArgs: ["--hide-scrollbars"] });
  undo.push(() => browser.close());
  const page = await browser.newPage({ viewport: null });
  await resize(page, { width: WIDTH, height: HEIGHT });
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  await page.addInitScript(remember, [endpoint, layout] as const);

  display = await screen();
  const data = path.join(world.root, "app-data");
  await mkdir(data);
  const last = JSON.stringify({ serverId: "srv_parity", workspaceId: workspace.id });
  await writeFile(path.join(data, "paseo:last-workspace-route-selection.json"), last);
  await writeFile(path.join(data, "workspace-layout-state.json"), layout);
  spawnOn(APP, [], { PASEO_LOCAL_DAEMON: endpoint, PASEO_APP_DATA: data, GPUI_X11_SCALE_FACTOR: String(SCALE) });

  const look = async (name: string): Promise<void> => {
    await delay(1_500);
    await page.screenshot({ path: path.join(folder, `${name}-original.png`) });
    x("import", "-window", "root", path.join(folder, `${name}-ours.png`));
  };
  const both = async (step: (page: any) => Promise<unknown>, ...ours: string[]): Promise<void> => {
    await step(page);
    x("xdotool", ...ours);
  };
  await page.goto(`http://${endpoint}/h/srv_parity/workspace/${workspace.id}`);
  await page.getByTestId(`workspace-tab-file_${FILES[0]}`).waitFor({ timeout: 20_000 });
  await delay(4_000);
  const window = x("xdotool", "search", "--name", "Paseo").trim().split("\n").at(-1) as string;
  x("xdotool", "windowsize", window, String(WIDTH * SCALE), String(HEIGHT * SCALE), "windowmove", window, "0", "0");
  x("xdotool", "windowfocus", window);
  /** Moves both mice to an element of the original, and presses a button there if one is given. */
  const point = async (testId: string, button?: "left" | "right"): Promise<void> => {
    const { x: left, y: top, width, height } = await page.getByTestId(testId).filter({ visible: true }).first().boundingBox();
    const place: [number, number] = [left + width / 2, top + height / 2];
    const press = button ? ["click", button === "left" ? "1" : "3"] : [];
    const move = () => (button ? page.mouse.click(...place, { button }) : page.mouse.move(...place));
    await both(move, "mousemove", ...place.map((side) => String(Math.round(side * SCALE))), ...press);
  };
  const type = (keys: string) => both(() => page.keyboard.press(keys), "key", keys);
  const away = () => both(() => page.mouse.move(700, 790), "mousemove", String(700 * SCALE), String(790 * SCALE));
  for (const file of FILES) {
    await point(`workspace-tab-file_${file}`, "left");
    await away();
    await look(file.replace(/\W/g, "-"));
  }
  await point(`workspace-tab-file_${FILES[0]}`, "left");
  await point(`workspace-tab-file_${FILES[1]}`);
  await look("tooltip");
  await point(`workspace-tab-file_${FILES[1]}`, "right");
  await look("menu");
  await type("Escape");
  await client.close?.();
} finally {
  for (const step of undo.reverse()) await step();
}

/** The tabs of the workspace, as both apps keep them. */
function kept(workspace: string): string {
  const now = 1_767_225_600_000;
  const tab = (target: Record<string, string>, tabId: string) => ({ tabId, target, createdAt: now });
  const files = FILES.map((file) => tab({ kind: "file", path: file }, `file_${file}`));
  const tools = ["files", "changes_tree"].map((kind) => tab({ kind }, kind));
  const pane = (id: string, tabs: typeof files, more = {}) => ({
    kind: "pane",
    pane: { id, tabIds: tabs.map((tab) => tab.tabId), tabs, focusedTabId: tabs[0]!.tabId, ...more },
  });
  const group = {
    id: "workspace-root",
    direction: "horizontal",
    children: [pane("main", files), pane("explorer", tools, { hidden: true })],
    sizes: [0.78, 0.22],
  };
  const layout = { root: { kind: "group", group }, focusedPaneId: "main" };
  const state = { layoutByWorkspace: { [workspace]: layout }, explorerSidebarPaneIdByWorkspace: { [workspace]: "explorer" } };
  return JSON.stringify({ state, version: 2 });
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
function remember([endpoint, layout]: readonly [string, string]): void {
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
  localStorage.setItem("workspace-layout-state", layout);
  // Without the size, the original takes the settings for old ones and shows smaller text.
  localStorage.setItem("@paseo:app-settings", JSON.stringify({ theme: "light", contentFontSize: 15 }));
  localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
}
