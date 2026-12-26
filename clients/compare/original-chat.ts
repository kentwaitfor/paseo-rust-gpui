// Shows Markdown and tool calls in the chat of the original 0.22.4, without a window. Needs `npm ci` in parity.

import { cpSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { withoutProviders } from "../../parity/src/programs.ts";

import { originalDaemon } from "../../parity/src/daemon.ts";
import { BROWSER_KEEPS_AWAY } from "../../parity/src/sandbox.ts";
import { World } from "../../parity/src/world.ts";

const require = createRequire(new URL("../../parity/package.json", import.meta.url));
const { chromium } = require("playwright");

export interface Look {
  theme: string;
  size: { width: number; height: number };
  /** Gets every request of the app, and can answer it in place of the daemon with the type and the payload. */
  answer?: (request: any) => [type: string, payload: object] | undefined;
  /** The settings of the app that are not as usual. */
  settings?: Record<string, unknown>;
}

/** What a tool call read, wrote or changed, as Paseo tells its clients. */
export interface Call {
  type: "read" | "write" | "edit";
  filePath: string;
  content?: string;
  offset?: number;
  unifiedDiff?: string;
  oldString?: string;
  newString?: string;
}

/** How an agent tells of a call. It can't tell of one that writes, so that one is made of another on its way. */
function told({ type, filePath, content, offset, unifiedDiff, oldString, newString }: Call) {
  const text = content ?? unifiedDiff;
  return {
    title: filePath,
    kind: type === "edit" ? "edit" : "read",
    locations: [{ path: filePath }],
    rawInput: { offset, oldString, newString },
    content: text === undefined ? [] : [{ type: "content", content: { type: "text", text } }],
  };
}

/** Its scale is that of a real screen. Playwright's own only enlarges the picture, and text would sit elsewhere by half
 * a point. */
export const openBrowser = (options = {}) =>
  chromium.launch({ args: ["--disable-3d-apis", "--force-device-scale-factor=2", BROWSER_KEEPS_AWAY], ...options });

export async function resize(page: any, size: Look["size"]) {
  const metrics = { ...size, deviceScaleFactor: 0, mobile: false };
  await (await page.context().newCDPSession(page)).send("Emulation.setDeviceMetricsOverride", metrics);
}

/**
 * Calls `use` with a function that opens one of the texts or calls, by name, on a page of its own. `fill` puts more
 * into the repository first, and `seen` can ask the daemon about it.
 */
export async function withChats(
  texts: Record<string, string | Call>,
  use: (open: (name: string, look: Look) => Promise<any>) => Promise<void>,
  port = 47_630,
  fill: (repo: string) => void = () => {},
  seen?: (client: any, repo: string) => Promise<void>,
) {
  const settings = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
  const world = await World.create(originalDaemon(), "markdown", settings, port);
  const browser = await openBrowser();
  try {
    // What the texts show.
    cpSync(path.join(import.meta.dirname, "../paseo-ui/tests/pictures"), world.repo, { recursive: true });
    fill(world.repo);
    const command = [process.execPath, path.join(import.meta.dirname, "calling-agent.cjs")];
    const calling = { extends: "acp", label: "Calling", command };
    writeFileSync(
      path.join(world.root, "home/.paseo/config.json"),
      JSON.stringify({ version: 1, agents: { providers: { calling } } }),
    );
    await world.daemon.restart();
    const client = await world.connect();
    await client.fetchAgents({ subscribe: {} });
    const { workspace } = await client.openProject(world.repo);
    const agents = new Map(
      await Promise.all(
        Object.entries(texts).map(async ([name, text]) => {
          const place = { cwd: world.repo, workspaceId: workspace!.id, title: name };
          const { id } = await client.createAgent(
            typeof text === "string"
              ? {
                  ...place,
                  provider: "mock",
                  modeId: "load-test",
                  model: "e2e-fast-stream",
                  providerOptions: { mockAssistantResponse: text },
                }
              : { ...place, provider: "calling" },
          );
          await client.sendMessage(id, typeof text === "string" ? "Show it" : JSON.stringify(told(text)));
          const { status } = await client.waitForFinish(id, 60_000);
          if (status !== "idle") throw new Error(`${name}: ${status}`);
          return [name, id] as const;
        }),
      ),
    );
    await seen?.(client, world.repo);
    const contexts = new Map<string, Promise<any>>();
    const contextFor = (theme: string) => {
      const context = contexts.get(theme) ?? makeContext(theme);
      contexts.set(theme, context);
      return context;
    };
    const makeContext = async (theme: string) => {
      const context = await browser.newContext({ viewport: null, locale: "en-US" });
      await context.addInitScript(prepare, { endpoint: `127.0.0.1:${world.daemon.port}`, theme, fonts: FONTS });
      return context;
    };
    await use(async (name, { theme, size, answer, settings = {} }) => {
      const context = await contextFor(theme);
      const page = await context.newPage();
      await page.addInitScript((own: object) => {
        const key = "@paseo:app-settings";
        localStorage.setItem(key, JSON.stringify({ ...JSON.parse(localStorage.getItem(key)!), ...own }));
      }, settings);
      const text = texts[name]!;
      if (typeof text !== "string" && text.type === "write") {
        await page.routeWebSocket(/./, (socket: any) => {
          const server = socket.connectToServer();
          socket.onMessage((message: any) => server.send(message));
          server.onMessage((message: any) =>
            socket.send(typeof message === "string" ? message.replaceAll('"type":"read"', '"type":"write"') : message),
          );
        });
      }
      if (answer) await page.routeWebSocket(/./, (socket: any) => answerSome(socket, answer));
      await resize(page, size);
      await page.goto(`http://127.0.0.1:${world.daemon.port}/h/srv_parity/agent/${agents.get(name)}`);
      const shown = typeof text === "string" ? "assistant-message" : "tool-call-badge";
      await page.getByTestId(shown).filter({ visible: true }).first().waitFor();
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

function answerSome(socket: any, answer: NonNullable<Look["answer"]>) {
  const server = socket.connectToServer();
  server.onMessage((sent: any) => {
    // The daemon tells of the pull request by itself too, and that would come in place of the answer.
    const told = typeof sent === "string" && sent.includes('"prStatus"') ? JSON.parse(sent) : undefined;
    if (told) delete told.message.payload.prStatus;
    socket.send(told ? JSON.stringify(told) : sent);
  });
  socket.onMessage((sent: any) => {
    const request = typeof sent === "string" ? JSON.parse(sent).message : undefined;
    const answered = request && answer(request);
    if (!answered) return server.send(sent);
    const [type, payload] = answered;
    socket.send(JSON.stringify({ type: "session", message: { type, payload: { requestId: request.requestId, ...payload } } }));
  });
}

/** Fonts that every computer of this kind has. The examples of paseo-ui use the same. */
export const FONTS = process.platform === "darwin" ? { ui: "system-ui", mono: "Menlo" } : { ui: "Liberation Sans", mono: "Liberation Mono" };

/** Runs in the page before the app. */
export function prepare({ endpoint, theme, fonts }: { endpoint: string; theme: string; fonts: typeof FONTS }) {
  const time = "2026-01-01T00:00:00.000Z";
  const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
  const host = { serverId: "srv_parity", label: "parity-host", connections: [connection], preferredConnectionId: connection.id, createdAt: time, updatedAt: time };
  localStorage.setItem("@paseo:daemon-registry", JSON.stringify([host]));
  localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
  localStorage.setItem("@paseo:app-settings", JSON.stringify({ theme, uiFontFamily: fonts.ui, monoFontFamily: fonts.mono, contentFontSize: 15, codeFontSize: 12, uiBaseFontSize: 14 }));
}
