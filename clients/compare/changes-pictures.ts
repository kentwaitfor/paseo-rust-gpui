// Takes pictures of the panel of changes in Paseo's web app, and writes down the changes that are in
// them. `paseo-changes-view/examples/changes-pictures.rs` draws the same in the port.
//
//   node changes-pictures.ts <folder> [pattern of names]

import { writeFileSync } from "node:fs";
import path from "node:path";
import { change } from "./changed-repo.ts";
import { withChats } from "./original-chat.ts";

const PORT = 47_630;
const [folder, only = ""] = process.argv.slice(2);
if (!folder) throw new Error("say where the pictures go");

const seen = (page: any, id: string) => page.getByTestId(id).filter({ visible: true }).first();
const click = (id: string, button = "left") => (page: any) => seen(page, id).click({ button });
const inline = async (page: any) => {
  await click("changes-options-menu")(page);
  await page.waitForTimeout(400);
  await click("changes-toggle-inline-diff")(page);
  await page.waitForTimeout(700);
};
const cases: Record<string, (page: any) => Promise<void>> = {
  tree: async () => {},
  hover: (page) => seen(page, "diff-tree-file-1").hover(),
  closed: click("diff-folder-src/app-toggle"),
  file: click("diff-tree-file-1", "right"),
  folder: click("diff-folder-src/app", "right"),
  modes: click("changes-diff-status-trigger"),
  options: click("changes-options-menu"),
  inline,
  "inline-options": async (page) => {
    await inline(page);
    await click("changes-options-menu")(page);
  },
  "text-menu": async (page) => {
    await inline(page);
    const { x, y } = await seen(page, "git-diff-scroll").boundingBox();
    await page.mouse.click(x + 100, y + 60, { button: "right" });
  },
  commits: click("commits-section-header"),
  "commits-hover": async (page) => {
    await click("commits-section-header")(page);
    await page.waitForTimeout(700);
    await page.locator('[data-testid^="commit-row-"]').nth(1).hover();
  },
  branches: click("changes-branch-switcher"),
  "branch-tooltip": (page) => seen(page, "changes-branch-switcher").hover(),
  git: async () => {},
  "git-hover": (page) => seen(page, "changes-primary-cta").hover(),
  "git-open": click("changes-primary-cta-caret"),
  both: async (page) => {
    await inline(page);
    await click("changes-toggle-tree")(page);
  },
};

/** The same in a narrow window. */
const onPhone: typeof cases = {
  phone: async () => {},
  "phone-git": click("changes-actions-menu-trigger"),
  "phone-jump": click("changes-jump-to-file"),
  "phone-branches": click("changes-branch-switcher"),
};

async function take(open: any) {
  for (const theme of ["light", "dark"]) {
    for (const [name, act] of Object.entries({ ...cases, ...onPhone })) {
      if (!new RegExp(only).test(name)) continue;
      const isPhone = name in onPhone;
      const size = isPhone ? { width: 390, height: 844 } : { width: 1200, height: 800 };
      const page = await open("one", { theme, size });
      if (!isPhone && !(await seen(page, "workspace-explorer-sidebar").isVisible())) {
        await click("workspace-explorer-toggle")(page);
      }
      await page.waitForTimeout(1500);
      await click(isPhone ? "workspace-explorer-toggle" : "workspace-tab-changes_tree")(page);
      if (isPhone) await page.waitForTimeout(1200);
      await act(page);
      await page.waitForTimeout(900);
      await page.screenshot({ path: path.join(folder!, `${name}-${theme}-original.png`) });
      const boxes = await page.evaluate(() =>
        [...document.querySelectorAll('[data-testid^="changes-"], [data-testid^="workspace-archive"], [data-testid^="commit"], [data-testid^="combobox"]')]
          .map((element) => [element, element.getBoundingClientRect()] as const)
          .filter(([, box]) => box.width > 0)
          .map(([element, box]) => `${element.getAttribute("data-testid")} ${box.x},${box.y} ${box.width}x${box.height}`),
      );
      writeFileSync(path.join(folder!, `${name}-${theme}.txt`), `${boxes.join("\n")}\n`);
      // What was opened and closed is kept there.
      await page.evaluate(() => localStorage.clear());
      await page.close();
    }
  }
}

async function keep(client: any, repo: string) {
  const diff = await client.getCheckoutDiff(repo, { mode: "all", baseRef: "main" });
  writeFileSync(path.join(folder!, "changed.json"), JSON.stringify(diff.files));
  const commits = await client.listCheckoutCommits(repo);
  writeFileSync(path.join(folder!, "commits.json"), JSON.stringify({ cwd: "/", requestId: "", error: null, ...commits }));
}

await withChats({ one: "Hello" }, take, PORT, change, keep);
