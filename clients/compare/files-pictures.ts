// Takes pictures of the tree of files in Paseo's web app, and writes down the files that are in them.
// `paseo-files-view/examples/files-pictures.rs` draws the same in the port.
//
//   node files-pictures.ts <folder> [pattern of names]

import { writeFileSync } from "node:fs";
import path from "node:path";
import { change } from "./changed-repo.ts";
import { withChats } from "./original-chat.ts";
import { THEMES } from "./picture-themes.ts";

const PORT = 47_640;
const [folder, only = ""] = process.argv.slice(2);
if (!folder) throw new Error("say where the pictures go");

const seen = (page: any, id: string) => page.getByTestId(id).filter({ visible: true }).first();
const row = (page: any, name: string) =>
  page.locator('[data-testid^="file-explorer-row-"]:not([data-testid$="-name"])').filter({ hasText: name }).first();
const open = async (page: any) => {
  await row(page, "src").click();
  await page.waitForTimeout(700);
  await row(page, "app").click();
};
const search = (text: string) => async (page: any) => {
  await seen(page, "files-filter-input").click();
  await page.keyboard.type(text);
  await page.waitForTimeout(700);
};
const menu = async (page: any, name: string, action?: string) => {
  await open(page);
  await page.waitForTimeout(700);
  await row(page, name).click({ button: "right" });
  if (action) await page.locator(`[data-testid^="file-explorer-row"][data-testid$="-${action}"]`).first().click();
};
const cases: Record<string, (page: any) => Promise<void>> = {
  all: async () => {},
  open,
  hover: async (page) => {
    await open(page);
    await row(page, "main.ts").hover();
  },
  file: (page) => menu(page, "main.ts"),
  folder: (page) => menu(page, "app"),
  area: async (page) => {
    const { x, y, height } = await seen(page, "files-empty-area").boundingBox();
    await page.mouse.click(x + 100, y + height - 200, { button: "right" });
  },
  rename: (page) => menu(page, "main.ts", "rename"),
  create: (page) => menu(page, "app", "new-file"),
  hidden: (page) => seen(page, "files-hidden-toggle").click(),
  found: search("ma"),
  "found-menu": async (page) => {
    await search("ma")(page);
    await seen(page, "file-filter-row-0").click({ button: "right" });
  },
  nothing: search("zzqq"),
};
const onPhone: typeof cases = { phone: open, "phone-menu": (page) => menu(page, "main.ts") };

async function take(openChat: any) {
  for (const theme of THEMES) {
    for (const [name, act] of Object.entries({ ...cases, ...onPhone })) {
      if (!new RegExp(only).test(name)) continue;
      const isPhone = name in onPhone;
      const size = isPhone ? { width: 390, height: 844 } : { width: 1200, height: 800 };
      const page = await openChat("one", { theme, size });
      if (isPhone || !(await seen(page, "workspace-explorer-sidebar").isVisible())) {
        await seen(page, "workspace-explorer-toggle").click();
      }
      await page.waitForTimeout(1500);
      await seen(page, "workspace-tab-files").click();
      await page.waitForTimeout(1200);
      await act(page);
      await page.waitForTimeout(900);
      await page.screenshot({ path: path.join(folder!, `files-${name}-${theme}-original.png`) });
      const boxes = await page.evaluate(() =>
        [...document.querySelectorAll('[data-testid^="file"], [data-testid^="workspace-tab"]')]
          .map((element) => [element, element.getBoundingClientRect()] as const)
          .filter(([, box]) => box.width > 0)
          .map(([element, box]) => `${element.getAttribute("data-testid")} ${box.x},${box.y} ${box.width}x${box.height}`),
      );
      writeFileSync(path.join(folder!, `files-${name}-${theme}.txt`), `${boxes.join("\n")}\n`);
      // What was opened and closed is kept there.
      await page.evaluate(() => localStorage.clear());
      await page.close();
    }
  }
}

async function keep(client: any, repo: string) {
  const known: Record<string, unknown> = {};
  for (const name of [".", "src", "src/app"]) known[name] = (await client.listDirectory(repo, name)).entries;
  const wanted = { cwd: repo, query: "ma", includeFiles: true, includeDirectories: true, limit: 100 };
  const { entries: found } = await client.getDirectorySuggestions(wanted);
  writeFileSync(path.join(folder!, "files.json"), JSON.stringify({ known, found }));
}

await withChats({ one: "Hello" }, take, PORT, change, keep);
