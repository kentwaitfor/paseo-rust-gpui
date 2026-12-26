import { mkdir, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import type { Page } from "playwright";
import { captureFolder, originalDaemon } from "../daemon.ts";
import { withoutProviders } from "../programs.ts";
import { continueInSandbox } from "../sandbox.ts";
import { World } from "../world.ts";
import { looksSame } from "./image.ts";
import { type Screen, screens } from "./list.ts";
import { type Seeded, seed } from "./seed.ts";
import { type OpenApp, openDesktop, openWeb, type Theme } from "./targets.ts";

const SCREENS = path.join(import.meta.dirname, "..", "..", "screens");
const OUTPUT = path.join(SCREENS, path.basename(captureFolder()));
const USAGE = `Usage: npm run screens -- <web-wide|web-phone|desktop> [--app <desktop app>] [--only <name>]

Takes every screen twice, in light and dark, and reports any that differ between the two.`;

const FIRST_PORT = 47_610;
const TARGETS = ["web-wide", "web-phone", "desktop"];
const THEMES: Theme[] = ["light", "dark"];

interface Shot {
  image: Buffer;
  elements: string;
}

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { app: { type: "string" }, only: { type: "string" } },
});
const target = positionals[0] ?? "";
if (!TARGETS.includes(target) || (target === "desktop") !== Boolean(values.app)) {
  console.error(USAGE);
  process.exit(2);
}
const chosen = screens.filter(
  ({ name, wideOnly }) =>
    (!values.only || name === values.only) && !(wideOnly && target === "web-phone"),
);

continueInSandbox(SCREENS);

let different = 0;
const results = await Promise.allSettled(
  THEMES.map(async (theme) => {
    const first = await takeAll(theme);
    const second = await takeAll(theme);
    const folder = path.join(OUTPUT, `${target}-${theme}`);
    if (!values.only) await rm(folder, { recursive: true, force: true });
    await mkdir(folder, { recursive: true });
    for (const [name, shot] of first) {
      const again = second.get(name);
      const sameLayout = shot.elements === again?.elements;
      const sameImage = again !== undefined && looksSame(again.image, shot.image);
      if (!sameLayout || !sameImage) {
        different++;
        console.log(`differs ${theme} ${name}:${sameLayout ? "" : " layout"}${sameImage ? "" : " image"}`);
        if (again) await writeFile(path.join(folder, `${name}.second.png`), again.image);
      }
      await writeFile(path.join(folder, `${name}.png`), shot.image);
      await writeFile(path.join(folder, `${name}.json`), shot.elements);
    }
  }),
);
// Both themes have stopped their daemons by now, so failing here leaves nothing running.
for (const result of results) if (result.status === "rejected") throw result.reason;
console.log(`${chosen.length * THEMES.length} screens taken twice, ${different} differ`);

async function takeAll(theme: Theme): Promise<Map<string, Shot>> {
  const port = FIRST_PORT + TARGETS.indexOf(target) * THEMES.length + THEMES.indexOf(theme);
  const env = {
    PASEO_WEB_UI_ENABLED: "1",
    // Without the usual program folders, no agent installed on this machine shows up.
    PATH: withoutProviders("/usr/bin:/bin"),
  };
  const world = await World.create(originalDaemon(), `screens/${target}-${theme}`, env, port);
  let app: OpenApp | undefined;
  try {
    app = values.app ? await openDesktop(world, values.app) : await openWeb(world, target === "web-phone" ? "phone" : "wide");
    const shots = new Map<string, Shot>();
    const client = await world.connect();
    let seeded: Seeded | undefined;
    for (const screen of chosen) {
      if (screen.needs === "seeded") seeded ??= await seed(world, client);
      if (seeded) await screen.prepare?.(world, client, seeded);
      const page = await app.newPage(theme);
      try {
        shots.set(screen.name, await take(page, app.origin, screen, seeded, world));
      } catch (error) {
        const picture = path.join(world.root, "failed.png");
        await page.screenshot({ path: picture }).catch(() => undefined);
        throw new Error(`${theme} ${screen.name}: ${(error as Error).message}\nSee ${picture}`);
      }
      if (target !== "desktop") await page.context().close();
    }
    return shots;
  } finally {
    await app?.close();
    await world.dispose();
  }
}

async function take(
  page: Page,
  origin: string,
  screen: Screen,
  seeded: Seeded | undefined,
  world: World,
): Promise<Shot> {
  const agentId = screen.agent && (seeded?.[screen.agent] as string);
  const started = agentId && seeded?.startedAt[agentId];
  const endpoint = `127.0.0.1:${world.daemon.port}`;
  await page.addInitScript(prepareStorage, { endpoint, firstRun: screen.firstRun ?? false });
  await page.goto(`${origin}${screen.path(seeded as Seeded)}`);
  if (target === "desktop") {
    for (const testId of screen.desktopClicks ?? []) {
      await page.getByTestId(testId).filter({ visible: true }).first().click({ timeout: 10_000 });
    }
    await page.mouse.move(0, 0);
  }
  await page.locator(screen.ready).filter({ visible: true }).first().waitFor({ timeout: 10_000 });
  await screen.act?.(page);
  // No seeded agent is just running. Two may show a running mark until the app learns that they wait for an answer.
  await page.waitForFunction(
    () => !document.querySelector('[data-testid="sidebar-usage-skeleton"], [data-testid="status-ring"]'),
  );
  const now = started || (seeded?.finishedAt ?? new Date().toISOString());
  await page.evaluate(stopClock, Date.parse(now) + 5_500);
  await page.evaluate(setMessageTimes, "12:00 PM");
  const image = await settledImage(page);
  return { image, elements: await namedElements(page, world.root) };
}

/** Runs in the page before the app: the app starts out knowing the test daemon. */
function prepareStorage({ endpoint, firstRun }: { endpoint: string; firstRun: boolean }): void {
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
  // The desktop app keeps one page for all screens, so each one starts by forgetting the last.
  localStorage.clear();
  localStorage.setItem("@paseo:daemon-registry", JSON.stringify([host]));
  if (!firstRun) localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
}

/**
 * Runs in the page: a still clock keeps "now" and "5s" from moving on. It stops only once the screen
 * has loaded, and only for dates, because Paseo does not draw changed lines while frames stand still.
 */
function stopClock(now: number): void {
  const RealDate = Date;
  window.Date = new Proxy(RealDate, {
    construct: (target, args) => Reflect.construct(target, args.length ? args : [now]),
    get: (target, key) => (key === "now" ? () => now : Reflect.get(target, key)),
  });
}

/** Runs in the page: message times come from the daemon's clock, which these runs cannot stop. */
function setMessageTimes(time: string): void {
  for (const element of document.querySelectorAll('[data-testid="user-message-timestamp"]')) {
    const text = document.createTreeWalker(element, NodeFilter.SHOW_TEXT).nextNode();
    if (text) text.nodeValue = time;
  }
}

/** Waits until nothing moves: four images in a row that look the same. */
async function settledImage(page: Page): Promise<Buffer> {
  await page.evaluate(() => document.fonts.ready);
  const deadline = Date.now() + 15_000;
  let last: Buffer | undefined;
  let equal = 0;
  // Running times are redrawn once a second, so stay still for longer than that.
  while (equal < 3) {
    if (Date.now() > deadline) throw new Error("the screen never stopped changing");
    await page.waitForTimeout(400);
    const image = await page.screenshot({ animations: "disabled", caret: "hide" });
    equal = last && looksSame(image, last) ? equal + 1 : 0;
    last = image;
  }
  return last as Buffer;
}

/** Position and own text of every element that Paseo gave a test ID, in CSS pixels. */
async function namedElements(page: Page, root: string): Promise<string> {
  const elements = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("[data-testid]")].flatMap((element) => {
      const { x, y, width, height } = element.getBoundingClientRect();
      if (!element.checkVisibility({ visibilityProperty: true, opacityProperty: true }) || width * height === 0) return [];
      const box = [x, y, width, height].map((value) => Math.round(value * 100) / 100);
      const hasNamedChild = element.querySelector("[data-testid]") !== null;
      const text = hasNamedChild ? undefined : element.innerText?.trim() || undefined;
      return [{ id: element.dataset.testid, box, text }];
    }),
  );
  const lines = elements.map((element) => JSON.stringify(element)).join(",\n");
  return `[\n${lines}\n]\n`
    .replaceAll(root, "<root>")
    .replaceAll(/(wks|prj)_[0-9a-f]{16}/g, "<$1>")
    .replaceAll(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/g, "<id>");
}
