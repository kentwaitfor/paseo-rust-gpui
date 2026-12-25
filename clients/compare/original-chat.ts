// Shows Markdown in the chat of the original 0.22.4, without a window. Needs `npm ci` in parity.

import { cpSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

import { originalDaemon } from "../../parity/src/daemon.ts";
import { World } from "../../parity/src/world.ts";

const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");

export interface Look {
  theme: string;
  size: { width: number; height: number };
}

/** Calls `use` with a function that opens one of the texts, by name, on a page of its own. */
export async function withChats(
  texts: Record<string, string>,
  use: (open: (name: string, look: Look) => Promise<any>) => Promise<void>,
  port = 47_630,
) {
  const settings = { PASEO_WEB_UI_ENABLED: "1", PATH: "/usr/bin:/bin" };
  const world = await World.create(originalDaemon(), "markdown", settings, port);
  // The scale of a real screen. Playwright's own only enlarges the picture, and text would sit elsewhere by half a
  // point.
  const browser = await chromium.launch({ args: ["--disable-3d-apis", "--force-device-scale-factor=2"] });
  try {
    // What the texts show.
    cpSync(path.join(import.meta.dirname, "../paseo-ui/tests/pictures"), world.repo, { recursive: true });
    const client = await world.connect();
    await client.fetchAgents({ subscribe: {} });
    const { workspace } = await client.openProject(world.repo);
    const agents = new Map(
      await Promise.all(
        Object.entries(texts).map(async ([name, text]) => {
          const { id } = await client.createAgent({
            provider: "mock",
            cwd: world.repo,
            workspaceId: workspace!.id,
            title: name,
            modeId: "load-test",
            model: "e2e-fast-stream",
            providerOptions: { mockAssistantResponse: text },
          });
          await client.sendMessage(id, "Show it");
          const { status } = await client.waitForFinish(id, 60_000);
          if (status !== "idle") throw new Error(`${name}: ${status}`);
          return [name, id] as const;
        }),
      ),
    );
    const contexts = new Map<string, Promise<any>>();
    const contextFor = (theme: string) => {
      const context = contexts.get(theme) ?? makeContext(theme);
      contexts.set(theme, context);
      return context;
    };
    const makeContext = async (theme: string) => {
      const context = await browser.newContext({ viewport: null, locale: "en-US" });
      await context.addInitScript(prepare, { endpoint: `127.0.0.1:${world.daemon.port}`, theme });
      return context;
    };
    await use(async (name, { theme, size }) => {
      const context = await contextFor(theme);
      const page = await context.newPage();
      const metrics = { ...size, deviceScaleFactor: 0, mobile: false };
      await (await context.newCDPSession(page)).send("Emulation.setDeviceMetricsOverride", metrics);
      await page.goto(`http://127.0.0.1:${world.daemon.port}/h/srv_parity/agent/${agents.get(name)}`);
      await page.getByTestId("assistant-message").filter({ visible: true }).first().waitFor();
      await page.waitForTimeout(1200);
      await page.evaluate(() => document.fonts.ready);
      if ((await page.evaluate(() => devicePixelRatio)) !== 2) throw new Error("the scale is not 2");
      return page;
    });
  } finally {
    await browser.close();
    await world.dispose();
  }
}

/** Runs in the page before the app. */
function prepare({ endpoint, theme }: { endpoint: string; theme: string }) {
  const time = "2026-01-01T00:00:00.000Z";
  const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
  const host = { serverId: "srv_parity", label: "parity-host", connections: [connection], preferredConnectionId: connection.id, createdAt: time, updatedAt: time };
  localStorage.setItem("@paseo:daemon-registry", JSON.stringify([host]));
  localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
  localStorage.setItem("@paseo:app-settings", JSON.stringify({ theme, uiFontFamily: "Liberation Sans", monoFontFamily: "Liberation Mono", contentFontSize: 15, codeFontSize: 12, uiBaseFontSize: 14 }));
}
