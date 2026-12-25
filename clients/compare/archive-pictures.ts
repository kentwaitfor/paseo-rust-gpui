// Draws the card beside a workspace, and how a workspace is archived and a project removed from the sidebar, in Paseo's
// web app and in ours, and saves the pictures side by side. `side-by-side.ts` tells what it needs.
//
//   node archive-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider.

import { writeFile } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node archive-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "archive", env);
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const source = {
    kind: "worktree" as const,
    cwd: world.repo,
    action: "branch-off" as const,
    worktreeSlug: "tree",
    branchName: "tree",
  };
  const { workspace: tree, error } = await client.createWorkspace({ source });
  if (!tree?.workspaceDirectory) throw new Error(`The worktree was not made: ${error}`);
  await writeFile(path.join(tree.workspaceDirectory, "new.txt"), "one\ntwo\n");

  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const parts = '[data-testid^="sidebar-workspace-"], [data-testid*="hover-card"], [data-testid^="workspace-archived"], [role="menu"], [role="dialog"]';
    const look = (name: string) => both.look(name, parts);
    const row = `sidebar-workspace-row-srv_parity:${tree.id}`;
    const button = `sidebar-workspace-archive-button-srv_parity:${tree.id}`;
    const { page } = both;
    const undo = () => page.getByTestId("workspace-archived-toast-undo");

    await both.point(row);
    await look("hovered");
    await both.point("hover-card-workspace-cwd");
    await look("card-folder");
    await both.click("hover-card-workspace-branch");
    await look("card-copied");
    await both.press("Escape", "Escape");
    await both.point("sidebar-settings");
    await both.point(row);
    await both.point(button);
    await look("button");
    await both.click(row, "right");
    await look("menu");
    await both.press("Escape", "Escape");
    await both.click(button);
    // The browser says no for the original.
    await look("question");
    await both.press("Escape", "Escape");
    await delay(500);

    // Each in turn, so that the other shows what came of it.
    await both.point(row);
    const { x, y } = await both.point(button);
    // In a browser this is a question of the browser itself.
    page.once("dialog", (question: { accept(): Promise<void> }) => question.accept());
    await page.mouse.click(x, y);
    await undo().waitFor({ timeout: 10_000 });
    await look("archived-by-original");
    await undo().click();
    await page.getByTestId(row).waitFor({ timeout: 20_000 });
    await look("back-by-original");

    await both.point(row);
    await both.point(button);
    both.ours("xdotool", "click", "1");
    await delay(700);
    both.ours("xdotool", "key", "Return");
    await page.getByTestId(row).waitFor({ state: "detached", timeout: 10_000 });
    await look("archived-by-ours");
    both.ours("xdotool", "key", "ctrl+z");
    await page.getByTestId(row).waitFor({ timeout: 20_000 });
    await look("back-by-ours");

    const project = (await page.locator('[data-testid^="sidebar-project-row-"]').getAttribute("data-testid")) as string;
    await both.click(project, "right");
    await look("project-menu");
    await page.keyboard.press("Escape");
    // The last item. The first two of the original are missing in ours.
    both.ours("xdotool", "key", "Down", "Return");
    await look("project-question");
    both.ours("xdotool", "key", "Return");
    await page.getByTestId(project).waitFor({ state: "detached", timeout: 20_000 });
    await look("project-gone");
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
