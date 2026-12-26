// Draws the sheet for adding a project in Paseo's web app and in ours, both with the original daemon, and saves the
// pictures side by side, with the places of the original's elements. Needs Linux, Xvfb and xdotool, `npm ci` in parity,
// and `cargo build -p paseo-app` in clients.
//
//   node adding-pictures.ts <folder for the pictures>
//
// No window opens on the user's screen, Paseo finds no real provider, and a stand-in answers for `gh`.

import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { BROWSER_KEEPS_AWAY } from "../../parity/src/sandbox.ts";
import { World, worldFolder } from "../../parity/src/world.ts";

const { chromium } = await import(import.meta.resolve("../../parity/node_modules/playwright/index.mjs"));

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node adding-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

const [WIDTH, HEIGHT, SCALE] = [1200, 800, 2];
/** Of a screen of its own. Another one may be in use by somebody else. */
let display = "";
const APP = path.join(import.meta.dirname, "../target/debug/paseo-app");

const repository = (id: string, name: string, description: string, isPrivate: boolean) => {
  const fullName = `parity/${name}`;
  const url = `https://github.com/${fullName}`;
  const updatedAt = "2026-01-01T00:00:00Z";
  return { id, name, fullName, nameWithOwner: fullName, description, isPrivate, updatedAt, url, sshUrl: `git@github.com:${fullName}.git` };
};
const repositories = [
  repository("1", "alphabet", "All letters", false),
  repository("2", "secret-letters", "A description that is much longer than a row of this list has space for, so that it is cut off", true),
  repository("3", "no-words", "", false),
];
const GH = `#!/bin/sh
case "$1 $2" in
  "repo list" | "search repos") cat <<'END'
${JSON.stringify(repositories)}
END
  ;;
  "config get") echo https ;;
esac
`;

const programs = path.join(await worldFolder("adding-programs"));
await mkdir(programs, { recursive: true });
await writeFile(path.join(programs, "gh"), GH, { mode: 0o755 });
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: `${programs}:${withoutProviders("/usr/bin:/bin")}` };
const world = await World.create(originalDaemon(), "adding", env);
const undo: (() => unknown)[] = [() => world.dispose()];
try {
  for (const name of ["alphabet", "alpine/hut", "projects/alpha", "projects/beta", "projects/gamma", "projects/delta"]) {
    await mkdir(path.join(world.root, "home", name), { recursive: true });
  }
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");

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

  const places: Record<string, unknown> = {};
  const look = async (name: string): Promise<void> => {
    await delay(1_500);
    await page.screenshot({ path: path.join(folder, `${name}-original.png`) });
    x("import", "-window", "root", path.join(folder, `${name}-ours.png`));
    places[name] = await page.evaluate(() =>
      [...document.querySelectorAll('[data-testid^="add-project-flow"], [role="dialog"]')].map((element) => {
        const { x, y, width, height } = element.getBoundingClientRect();
        return [element.getAttribute("data-testid") ?? "dialog", x, y, width, height];
      }),
    );
  };
  /** Clicks in both where the original has it. */
  const click = async (id: string): Promise<void> => {
    const box = await page.getByTestId(id).first().boundingBox();
    const [left, top] = [box.x + box.width / 2, box.y + box.height / 2];
    await page.mouse.click(left, top);
    x("xdotool", "mousemove", String(Math.round(left * SCALE)), String(Math.round(top * SCALE)), "click", "1");
    await delay(300);
  };
  const type = async (text: string): Promise<void> => {
    await page.keyboard.type(text);
    x("xdotool", "type", text);
  };
  const press = async (original: string, ours: string): Promise<void> => {
    await page.keyboard.press(original);
    x("xdotool", "key", ours);
    await delay(300);
  };

  await page.goto(`http://${endpoint}/h/srv_parity/workspace/${workspace.id}`);
  await page.getByTestId("sidebar-add-project").first().waitFor({ timeout: 20_000 });
  await delay(4_000);
  const window = x("xdotool", "search", "--name", "Paseo").trim().split("\n").at(-1) as string;
  x("xdotool", "windowsize", window, String(WIDTH * SCALE), String(HEIGHT * SCALE), "windowmove", window, "0", "0");
  x("xdotool", "windowfocus", window);
  await delay(500);

  await click("sidebar-add-project");
  await look("existing");
  await type("alp");
  await look("existing-found");
  await press("ArrowDown", "Down");
  await look("existing-second");
  await press("Control+a", "ctrl+a");
  await type("zzz");
  await look("existing-nothing");
  await click("add-project-flow-tab-clone");
  await look("clone");
  await press("ArrowDown", "Down");
  await look("clone-second");
  await click("add-project-flow-location");
  await look("clone-locations");
  await press("Escape", "Escape");
  await click("add-project-flow-tab-new-folder");
  await look("folder");
  await type("a/b");
  await look("folder-wrong");
  await press("Escape", "Escape");
  await page.setViewportSize({ width: 390, height: 800 });
  x("xdotool", "windowsize", window, String(390 * SCALE), String(800 * SCALE));
  await delay(1_000);
  // On a phone the original has it in the sheet with more actions.
  for (const id of ["menu-button", "sidebar-more", "sidebar-add-project"]) {
    await page.getByTestId(id).first().click();
    await delay(700);
  }
  x("xdotool", "key", "ctrl+o");
  await delay(700);
  // The original moves the sheet up for a keyboard that is not there, so only keys fit both.
  await type("alp");
  await look("narrow-existing");
  await press("Control+2", "ctrl+2");
  await look("narrow-clone");
  await press("Control+3", "ctrl+3");
  await look("narrow-folder");
  // Ours can also do it.
  x("xdotool", "type", "made-by-ours");
  x("xdotool", "key", "Return");
  await delay(3_000);
  x("import", "-window", "root", path.join(folder, "added-ours.png"));
  if (!existsSync(path.join(world.root, "made-by-ours"))) throw new Error("Our app did not make the project");
  await writeFile(path.join(folder, "places.json"), JSON.stringify(places, null, 1));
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
