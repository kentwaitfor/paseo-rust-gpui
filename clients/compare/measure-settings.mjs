// Opens the settings of the original app and writes down where everything in them is. The Rust client has to put it in
// the same places: see paseo-settings-view/tests/places.rs. Needs `npm ci` in parity. No window opens.
//
//   node measure-settings.mjs <file> [--pictures <folder>] [--browser <program>]

import { mkdir, mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

import { Daemon, originalDaemon } from "../../parity/src/daemon.ts";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { pictures: { type: "string" }, browser: { type: "string" } },
});
const [file] = positionals;

const WIDE = { width: 1200, height: 1500 };
const PHONE = { width: 390, height: 1800 };
const looks = [
  { name: "root-phone", size: PHONE, page: "" },
  ...["general", "appearance", "chat", "notifications"].flatMap((page) => [
    { name: page, size: WIDE, page: `/${page}` },
    { name: `${page}-phone`, size: PHONE, page: `/${page}` },
  ]),
];

const home = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-client-test-"));
// Nobody's account may be used, so no provider is on.
const off = ["claude", "codex", "copilot", "opencode", "pi", "omp", "antigravity", "mistral-vibe", "muse"];
const providers = Object.fromEntries(off.map((id) => [id, { enabled: false }]));
await mkdir(path.join(home, ".paseo"));
await writeFile(path.join(home, ".paseo/config.json"), JSON.stringify({ version: 1, agents: { providers } }));
const daemon = await Daemon.start(originalDaemon(), {
  userHome: home, logFile: path.join(home, "daemon.log"), env: { PASEO_WEB_UI_ENABLED: "true" },
});
const { chromium } = createRequire(path.join(import.meta.dirname, "../../parity/package.json"))("playwright");
const browser = await chromium.launch({ executablePath: values.browser });
try {
  if (values.pictures) await mkdir(values.pictures, { recursive: true });
  const measured = [];
  for (const look of looks) measured.push(await measure(look));
  await writeFile(file, `[\n  ${measured.map((look) => JSON.stringify(look)).join(",\n  ")}\n]\n`);
} finally {
  await browser.close();
  await daemon.stop();
  await rm(home, { recursive: true, force: true });
}

async function measure({ name, size, page: route }) {
  const context = await browser.newContext({ viewport: size, deviceScaleFactor: 2, colorScheme: "dark" });
  const page = await context.newPage();
  await page.addInitScript(() => {
    localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: "2026-01-01T00:00:00Z" }));
  });
  await page.goto(`http://${new URL(daemon.url).host}/settings${route}`);
  const isAlonePage = size === PHONE && route !== "";
  const first = { general: "Language", appearance: "Theme", chat: "Sending" };
  await (isAlonePage ? page.getByText(first[route.slice(1)]) : page.getByTestId("settings-section-general")).first().waitFor();
  await page.mouse.move(size.width - 1, size.height - 1);
  await page.waitForTimeout(1500);
  if (values.pictures) await page.screenshot({ path: path.join(values.pictures, `${name}.png`) });
  const { places, texts } = await page.evaluate(() => {
    const isShown = (element) => element.checkVisibility({ visibilityProperty: true });
    const place = (own) => {
      const { x, y, width, height } = own.getBoundingClientRect();
      return [x, y, width, height];
    };
    const named = [...document.querySelectorAll("[data-testid]")].filter(isShown).map((own) => [own.dataset.testid, place(own)]);
    const isAlone = ([name]) => named.filter(([other]) => other === name).length === 1;
    const words = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const parent = node.parentElement;
      // The host is named after this machine.
      if (!node.data.trim() || !isShown(parent) || parent.closest('[data-testid="settings-host-picker"]')) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      words.push([node.data, place(range)]);
    }
    return { places: Object.fromEntries(named.filter(isAlone)), texts: words };
  });
  await context.close();
  return { name, size: [size.width, size.height], page: route.slice(1), places, texts };
}
