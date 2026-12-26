// Takes pictures of the panel of changes in Paseo's web app, and writes down the changes that are in
// them. `paseo-changes-view/examples/changes-pictures.rs` draws the same in the port.
//
//   node changes-pictures.ts <folder> [pattern of names]

import { writeFileSync } from "node:fs";
import path from "node:path";
import { change } from "./changed-repo.ts";
import { withChats } from "./original-chat.ts";
import { THEMES } from "./picture-themes.ts";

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
/** Points at a line of the changes, `y` below the top of the page, and presses the button that comes there. */
const comment = (y: number, text?: string, x = 100) => async (page: any) => {
  const there = await seen(page, "git-diff-scroll").boundingBox();
  await page.mouse.move(there.x + x, there.y + y);
  await page.waitForTimeout(200);
  await page.getByLabel("Add review comment").click();
  if (text === undefined) return;
  await page.keyboard.type(text);
  await page.keyboard.press("Control+Enter");
  await page.waitForTimeout(300);
};
/** Opens the tab of the oldest commit, which has a file. */
const openCommit = async (page: any) => {
  await click("commits-section-header")(page);
  await page.waitForTimeout(700);
  await page.locator('[data-testid^="commit-row-"]').last().click();
  await page.waitForTimeout(700);
  await page.mouse.move(5, 5);
};
const LONG = "This is about more than one line of the text, because it goes on and on, and then it is cut.";
/** One line with two comments, and another one with one. */
const commented = async (page: any) => {
  await inline(page);
  await comment(75, LONG)(page);
  await comment(75, "And this")(page);
  await page.mouse.move(5, 5);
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
  commit: openCommit,
  "commit-split": async (page) => {
    await openCommit(page);
    await click("commit-diff-toggle-layout")(page);
    await page.mouse.move(5, 5);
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
  "comment-point": async (page) => {
    await inline(page);
    const { x, y } = await seen(page, "git-diff-scroll").boundingBox();
    await page.mouse.move(x + 100, y + 75);
  },
  "comment-new": async (page) => {
    await inline(page);
    await comment(75)(page);
  },
  "comment-text": async (page) => {
    await inline(page);
    await comment(75)(page);
    await page.keyboard.type("One line\nand another");
  },
  "comment-saved": commented,
  "comment-hover": async (page) => {
    await commented(page);
    await page.getByLabel("Edit review comment").first().hover();
  },
  "comment-edit": async (page) => {
    await commented(page);
    await page.getByLabel("Edit review comment").first().click();
    await page.keyboard.type("Also: ");
  },
  "comment-covers": async (page) => {
    await commented(page);
    await seen(page, "git-diff-scroll").evaluate((element: any) => (element.scrollTop = 130));
  },
  "comment-split": async (page) => {
    await commented(page);
    await click("changes-options-menu")(page);
    await page.waitForTimeout(400);
    await click("changes-toggle-layout")(page);
    await page.waitForTimeout(700);
    // What was added is on the right.
    await comment(57, undefined, 250)(page);
  },
};

/** The same in a narrow window. */
const onPhone: typeof cases = {
  phone: async () => {},
  "phone-git": click("changes-actions-menu-trigger"),
  "phone-jump": click("changes-jump-to-file"),
  "phone-branches": click("changes-branch-switcher"),
  "phone-comment": async (page) => {
    await comment(75)(page);
    await page.waitForTimeout(700);
    // Filling the field moves the sheet out of its place.
    await page.getByPlaceholder("Leave a comment").click();
    await page.keyboard.type("One line\nand another");
  },
  "phone-commented": async (page) => {
    await comment(75)(page);
    await page.getByPlaceholder("Leave a comment").fill("One line\nand another");
    await page.getByLabel("Save review comment").click();
    await page.mouse.move(5, 5);
  },
};

async function take(open: any) {
  for (const theme of THEMES) {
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
        [...document.querySelectorAll('[data-testid^="changes-"], [data-testid^="workspace-archive"], [data-testid^="commit"], [data-testid^="combobox"], [data-testid*="review"], [aria-label*="feedback"]')]
          .map((element) => [element, element.getBoundingClientRect()] as const)
          .filter(([, box]) => box.width > 0)
          .map(([element, box]) => `${element.getAttribute("data-testid") ?? element.getAttribute("aria-label")} ${box.x},${box.y} ${box.width}x${box.height}`),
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
  const { sha, files } = commits.commits.filter((commit: any) => !commit.isOnBase).at(-1);
  const read = files.map(async (file: any) => (await client.getCommitFileDiff(repo, sha, file.path)).file);
  writeFileSync(path.join(folder!, "commit.json"), JSON.stringify(await Promise.all(read)));
}

await withChats({ one: "Hello" }, take, PORT, change, keep);
