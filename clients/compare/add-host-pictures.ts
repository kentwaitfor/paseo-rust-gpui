// Opens the ways to add a host in the original app, saves pictures and writes down where everything is. The Rust client
// has to look the same: see `add-host-pictures.rs` and the tests of `paseo-hosts-view`. No window opens, and nothing
// connects.
//
//   node add-host-pictures.ts <folder>

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { openBrowser, resize } from "./original-chat.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node add-host-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "add-host", env);
const browser = await openBrowser();
try {
  const measured: Record<string, unknown> = {};
  for (const [wide, size] of [["wide", { width: 1200, height: 800 }], ["phone", { width: 390, height: 844 }]] as const) {
    for (const theme of ["light", "dark"] as const) {
      const page = await browser.newPage({ viewport: null, colorScheme: theme });
      await resize(page, size);
      // A host that answers would leave the welcome behind.
      await page.routeWebSocket(/.*/, () => {});
      await page.goto(`${world.daemon.url.replace(/^ws/, "http").replace(/\/ws$/, "")}/welcome`);
      const look = async (state: string) => {
        await page.waitForTimeout(700);
        await page.screenshot({ path: path.join(folder, `${wide}-${theme}-${state}.png`) });
        measured[`${wide}-${theme}-${state}`] = await page.evaluate(() => {
          const named = [...document.querySelectorAll<HTMLElement>("[data-testid]")];
          const shown = named.filter((own) => own.checkVisibility({ visibilityProperty: true }));
          return Object.fromEntries(
            shown.map((own) => {
              const { x, y, width, height } = own.getBoundingClientRect();
              return [own.dataset.testid, [x, y, width, height]];
            }),
          );
        });
      };
      await page.getByTestId("welcome-paste-pairing-link").click();
      await look("link");
      await page.getByTestId("pair-link-submit").click();
      await look("link-missing");
      await page.getByTestId("pair-link-input").fill("https://app.paseo.sh");
      await page.getByTestId("pair-link-submit").click();
      await look("link-other");
      await page.getByTestId("pair-link-cancel").click();
      await page.getByTestId("add-host-method-direct").waitFor();
      await look("ways");
      await page.close();
    }
  }
  await writeFile(path.join(folder, "places.json"), JSON.stringify(measured, null, 1));
} finally {
  await browser.close();
  await world.dispose();
}
