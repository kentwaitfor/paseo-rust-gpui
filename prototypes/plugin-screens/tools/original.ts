// Takes pictures of the original Paseo with a plugin in it, to compare with.
//
//   node tools/original.ts <plugin folder> <folder for the pictures> <steps.mjs>
//
// The daemon gets a temporary home, a free port and only the mock provider. `steps.mjs` exports what to do in the page.
// It can also change what the daemon says, for what the mock provider never does.

import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { inflateRawSync } from "node:zlib";
import { chromium, type Page } from "../../../parity/node_modules/playwright/index.mjs";
import { originalDaemon } from "../../../parity/src/daemon.ts";
import { World } from "../../../parity/src/world.ts";

const [plugin, output, steps] = process.argv.slice(2);
if (!plugin || !output || !steps) throw new Error("usage: original.ts <plugin> <output> <steps.mjs>");
const { id } = JSON.parse(await readFile(path.join(plugin, "paseo-plugin.json"), "utf8"));
const { run, change, prepare } = await import(pathToFileURL(path.resolve(steps)).href);
await mkdir(output, { recursive: true });

const SIZE = { width: 1100, height: 800 };
const world = await World.create(originalDaemon(), `plugin-screens-${process.pid}`, { PASEO_WEB_UI_ENABLED: "1", PATH: "/usr/bin:/bin" });
const browser = await chromium.launch();
try {
  await prepare?.(world);
  const client = await world.observer();
  await client.fetchAgents({ subscribe: {} });
  await client.patchDaemonConfig({ pluginsEnabled: true });
  await client.installDirectoryPlugin(path.resolve(plugin));
  const { workspace } = await client.openProject(world.repo);
  const agent = await client.createAgent({
    provider: "mock", cwd: world.repo, workspaceId: workspace!.id, title: "Plugin", modeId: "load-test", model: "e2e-fast-stream",
  });
  const context = await browser.newContext({ viewport: SIZE, deviceScaleFactor: 1, colorScheme: "dark", timezoneId: "UTC", locale: "en-US" });
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const page = await context.newPage();
  page.on("pageerror", (error) => console.error("page:", error.message));
  if (change) await listen(page, change);
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  await page.addInitScript(remember, endpoint);
  const origin = `http://${endpoint}`;
  await page.goto(`${origin}/h/srv_parity/workspace/${workspace!.id}?open=agent:${agent.id}`);
  await page.getByRole("button", { name: "Allow", exact: true }).click({ timeout: 30_000 });
  await page.getByRole("textbox", { name: "Message agent..." }).filter({ visible: true }).first().waitFor({ timeout: 30_000 });
  // The same font on both sides, one that both find installed.
  const font = process.env.FONT ?? "DejaVu Sans";
  await page.addStyleTag({ content: `* { font-family: "${font}" !important; }` });
  const shot = async (name: string) => {
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(400);
    await writeFile(path.join(output, `${name}.png`), await page.screenshot({ caret: "hide" }));
    await writeFile(path.join(output, `${name}.json`), await boxes(page));
  };
  try {
    await run({ page, shot, client, agentId: agent.id, id, world });
  } catch (error) {
    await page.screenshot({ path: path.join(output, "failed.png") });
    throw error;
  }
} finally {
  await browser.close();
  await world.dispose();
}

/** Lets `change` see and change each message to the page. It returns what to send instead, or nothing to leave it. */
async function listen(page: Page, change: (message: unknown) => unknown): Promise<void> {
  await page.routeWebSocket(/\/ws/, (socket) => {
    const server = socket.connectToServer();
    const parts: Buffer[] = [];
    server.onMessage((data) => {
      let text = typeof data === "string" ? data : undefined;
      if (typeof data !== "string" && data[0] === 0x31 && data[2] === 0) {
        // Paseo's own frame around a long text: start 1, end 2, packed 4.
        const flags = data[3]!;
        if (flags & 1) parts.length = 0;
        parts.push(data.subarray(4));
        if (!(flags & 2)) return;
        const whole = Buffer.concat(parts);
        text = (flags & 4 ? inflateRawSync(whole) : whole).toString("utf8");
      }
      if (text === undefined) return socket.send(data);
      const changed = change(JSON.parse(text));
      socket.send(changed === undefined ? text : JSON.stringify(changed));
    });
  });
}

/** Runs in the page before the app: it knows the test daemon already. */
function remember(endpoint: string): void {
  const time = "2026-01-01T00:00:00.000Z";
  const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
  const host = { serverId: "srv_parity", label: "parity-host", connections: [connection], preferredConnectionId: connection.id, createdAt: time, updatedAt: time };
  localStorage.setItem("@paseo:daemon-registry", JSON.stringify([host]));
  localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
}

/** Where each visible text and box is. */
function boxes(page: Page): Promise<string> {
  return page.evaluate(() => {
    const lines = [...document.querySelectorAll<HTMLElement>("body *")].flatMap((element) => {
      const { x, y, width, height } = element.getBoundingClientRect();
      if (!width || !height || !element.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return [];
      const own = [...element.childNodes].filter((node) => node.nodeType === 3).map((node) => node.nodeValue).join("");
      const { fontSize, lineHeight, fontFamily } = getComputedStyle(element);
      return [JSON.stringify({ box: [x, y, width, height], text: own || undefined, font: own ? `${fontSize}/${lineHeight} ${fontFamily.slice(0, 40)}` : undefined, role: element.getAttribute("role") ?? undefined })];
    });
    return `${lines.join("\n")}\n`;
  });
}
