// Saves pictures of the original's dialog that lists the keyboard shortcuts. Needs `npm ci` in parity.
//
//   node shortcuts-pictures.ts <folder>
//
// The example `shortcuts` of paseo-ui draws ours with the same names.

import { mkdirSync } from "node:fs";
import path from "node:path";

import { withChats } from "./original-chat.ts";
import { THEMES } from "./picture-themes.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node shortcuts-pictures.ts <folder>");
mkdirSync(folder, { recursive: true });

const SIZES = { wide: { width: 1200, height: 800 }, phone: { width: 390, height: 844 } };

/** What is looked for in each picture. */
const WANTED = { all: "", some: "pane", keys: "ctrl", nothing: "nothing like it" };

await withChats({ chat: "Hello" }, async (open) => {
  for (const theme of THEMES) {
    for (const [shape, size] of Object.entries(SIZES)) {
      const page = await open("chat", { theme, size });
      await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      await page.keyboard.press("Shift+?");
      await page.getByTestId("keyboard-shortcuts-dialog-content").waitFor();
      await page.waitForTimeout(1000);
      // The browser brings the field into view while the sheet still comes from below, and moves the whole sheet.
      await page.evaluate(() => {
        for (const part of document.querySelectorAll("*")) {
          if (getComputedStyle(part).overflowY === "hidden") part.scrollTop = 0;
        }
      });
      const field = page.getByPlaceholder("Search shortcuts");
      await field.evaluate((it: HTMLElement) => it.focus({ preventScroll: true }));
      for (const [name, wanted] of Object.entries(WANTED)) {
        await field.fill(wanted);
        await page.waitForTimeout(500);
        await page.screenshot({ path: path.join(folder, `${shape}-${theme}-${name}.png`), caret: "hide" });
      }
      await page.close();
    }
  }
});
