// Chooses what the sidebar shows, and how, and manages the labels, in Paseo's web app and in ours, and saves the
// pictures side by side. `side-by-side.ts` tells what it needs.
//
//   node display-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider.

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";
import type { WorkspaceLabelColor } from "@getpaseo/protocol/workspace-labels";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node display-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "display", env);
try {
  // Without it, Paseo offers to set one up at the end of the sidebar, which ours does not yet.
  await writeFile(path.join(world.repo, "paseo.json"), JSON.stringify({ worktree: { setup: ["true"] } }));
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const source = { kind: "directory", path: world.repo, projectId: workspace.projectId } as const;
  const made = await client.createWorkspace({ source, title: "Second" });
  if (!made.workspace) throw new Error("A workspace was not made");
  const other = path.join(path.dirname(world.repo), "other");
  await mkdir(other);
  await client.openProject(other);
  const label = (workspaceId: string, name: string, color: WorkspaceLabelColor) =>
    client.setWorkspaceLabel({ workspaceId, label: { name, color }, assigned: true });
  await label(workspace.id, "Urgent", "red");
  await label(made.workspace.id, "Needs review", "sky");
  await label(made.workspace.id, "Later", "emerald");

  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const parts = '[data-testid^="sidebar-"], [data-testid^="workspace-label-"], [role="menu"], [role="dialog"]';
    const look = (name: string) => both.look(name, parts);
    const button = "sidebar-display-preferences-menu";
    const page = async (name: string) => {
      await both.click(button);
      await both.click(`sidebar-display-${name}`);
    };
    const close = async () => {
      await both.press("Escape", "Escape");
      await both.press("Escape", "Escape");
      await delay(300);
    };
    const manager = "workspace-label-manager";

    await look("list");
    await both.click(button);
    await look("menu");
    await close();
    for (const name of ["grouping", "sort", "title-source", "show", "project-filter", "label-filter"]) {
      await page(name);
      await look(name);
      await close();
    }
    await page("show");
    for (const item of ["branch", "project"]) await both.click(`sidebar-row-item-${item}`);
    await both.click("sidebar-workspace-trailing-timestamp");
    await look("all-items");
    await both.click("sidebar-display-checks");
    await look("checks");
    await close();
    await look("rows-with-all");
    for (const grouping of ["status", "none"]) {
      await page("grouping");
      await both.click(`sidebar-grouping-${grouping}`);
      await delay(300);
      await look(`by-${grouping}`);
    }
    await page("label-filter");
    await both.click("sidebar-label-filter-option-Later");
    await look("filtered");
    await both.click("sidebar-label-filter-clear");
    await both.click("sidebar-label-manage");
    await delay(500);
    await look("manage");
    await both.click(`${manager}-edit-Urgent`);
    await look("edit");
    await both.click("workspace-label-swatch-pink");
    await look("edit-changed");
    await both.click("sheet-header-back");
    await both.click(`${manager}-search`);
    await both.type("lat");
    await look("manage-search");
    await both.click(`${manager}-edit-Later`);
    await both.click("sheet-header-back");
    await look("search-after-back");
    await both.press("Escape", "Escape");
    await delay(500);

    await both.resize({ width: 390, height: 800 });
    await both.page.getByTestId("menu-button").first().click();
    both.ours("xdotool", "mousemove", "46", "46", "click", "1");
    await delay(1_000);
    await look("phone");
    await both.click(button);
    await delay(500);
    await look("phone-menu");
    await both.click("sidebar-display-show");
    await delay(500);
    await look("phone-show");
    // Beside the sheet, which closes it.
    await both.page.mouse.click(150, 20);
    both.ours("xdotool", "mousemove", "300", "40", "click", "1");
    await delay(700);
    await page("label-filter");
    await delay(500);
    await look("phone-labels");
    await both.click("sidebar-label-manage");
    await delay(900);
    await look("phone-manage");
    await both.click(`${manager}-edit-Urgent`);
    await delay(300);
    await look("phone-edit");
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
