// Draws what a person can do with a workspace of the sidebar, in Paseo's web app and in ours, and saves the pictures side
// by side. `side-by-side.ts` tells what it needs.
//
//   node workspace-actions-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider.

import { parseArgs } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node workspace-actions-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "actions", env);
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const key = `srv_parity:${workspace.id}`;
  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const parts = '[data-testid^="sidebar-workspace-"], [role="menu"], [role="dialog"]';
    const look = (name: string) => both.look(name, parts);
    const row = `sidebar-workspace-row-${key}`;
    const item = (what: string) => `sidebar-workspace-menu-${what}-${key}`;

    await both.point(row);
    await look("hovered");
    await both.point(`sidebar-workspace-kebab-${key}`);
    await look("dots");
    await both.click(`sidebar-workspace-kebab-${key}`);
    await look("menu");
    await both.press("Escape", "Escape");
    await both.click(row, "right");
    await look("right-click");
    await both.click(item("copy-path"));
    await look("copied");
    await delay(3_000);
    await both.click(row, "right");
    await both.click(item("rename"));
    await look("title-field");
    await both.press("Escape", "Escape");

    // Ours alone, so that the original shows what came of it.
    const menu = (await both.page.getByTestId(row).boundingBox()) as { x: number; y: number; width: number; height: number };
    const [x, y] = [menu.x + menu.width / 2, menu.y + menu.height / 2].map((at) => String(at * 2)) as [string, string];
    both.ours("xdotool", "mousemove", x, y, "click", "3");
    await delay(700);
    // The third item, below "Copy path" and "Copy branch name".
    both.ours("xdotool", "key", "Down", "Down", "Return");
    await delay(700);
    both.ours("xdotool", "type", "Written by ours");
    both.ours("xdotool", "key", "Return");
    await both.page.getByTestId(`sidebar-workspace-title-${key}`).getByText("Written by ours").waitFor({ timeout: 5_000 });
    await look("renamed");

    await both.resize({ width: 390, height: 800 });
    await both.page.getByTestId("menu-button").first().click();
    both.ours("xdotool", "mousemove", "46", "46", "click", "1");
    await delay(1_000);
    await look("phone");
    await both.click(`sidebar-workspace-kebab-${key}`);
    await look("phone-menu");
    // Paseo's sheet has three more rows, which are not in ours yet.
    const { x: left, y: top } = await both.point(item("rename"));
    await both.page.mouse.click(left, top);
    both.ours("xdotool", "mousemove", String(left * 2), String((top + 3 * 44) * 2), "click", "1");
    await look("phone-title");
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
