// Goes through the first setup of the original app, saves pictures and writes down where everything is. The Rust client
// has to look the same: see `setup-pictures.rs` and the tests of `paseo-setup-view`. No window opens, and no provider
// starts.
//
//   node setup-pictures.ts <folder>

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { openBrowser, resize } from "./original-chat.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node setup-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "setup", env);
const browser = await openBrowser();
try {
  const measured: Record<string, unknown> = {};
  for (const [wide, size] of [["wide", { width: 1200, height: 800 }], ["phone", { width: 390, height: 844 }]] as const) {
    for (const theme of ["light", "dark"] as const) {
      const page = await browser.newPage({ viewport: null, colorScheme: theme });
      await resize(page, size);
      await page.goto(world.daemon.url.replace(/^ws/, "http").replace(/\/ws$/, ""));
      await page.getByRole("button", { name: "Skip setup" }).waitFor();
      const look = async (state: string) => {
        await page.waitForTimeout(900);
        await page.screenshot({ path: path.join(folder, `${wide}-${theme}-${state}.png`) });
        measured[`${wide}-${theme}-${state}`] = await page.evaluate(() => {
          // What has a role, and every line of text.
          const all = [...document.querySelectorAll<HTMLElement>("[role], [data-testid], [dir]")];
          const shown = all.filter((own) => own.checkVisibility({ visibilityProperty: true }));
          return shown.map((own) => {
            const { x, y, width, height } = own.getBoundingClientRect();
            const name = own.dataset.testid ?? own.getAttribute("aria-label") ?? own.textContent?.slice(0, 40);
            return [own.getAttribute("role") ?? "", name, x, y, width, height].join(" | ");
          });
        });
      };
      for (const step of ["appearance", "providers", "projects", "orchestration"]) {
        await look(step);
        if (step !== "orchestration") await page.getByRole("button", { name: "Continue" }).click();
      }
      await page.close();
    }
  }
  await writeFile(path.join(folder, "places.json"), JSON.stringify(measured, null, 1));
} finally {
  await browser.close();
  await world.dispose();
}
