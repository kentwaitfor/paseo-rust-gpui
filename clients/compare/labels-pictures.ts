// Gives a workspace of the sidebar some labels, in Paseo's web app and in ours, and saves the pictures side by side.
// `side-by-side.ts` tells what it needs.
//
//   node labels-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider.

import { parseArgs } from "node:util";
import { setTimeout as delay } from "node:timers/promises";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";
import type { WorkspaceLabelColor } from "@getpaseo/protocol/workspace-labels";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node labels-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "labels", env);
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

    const label = (name: string, color: WorkspaceLabelColor, assigned: boolean) =>
      client.setWorkspaceLabel({ workspaceId: workspace.id, label: { name, color }, assigned });
    const open = async () => {
      await both.click(row, "right");
      await both.click(item("labels"));
    };
    const create = "workspace-label-picker-create";

    await open();
    await look("none");
    await both.click(create);
    await look("new");
    // Each app makes one of its own.
    await both.page.keyboard.type("Made by Paseo");
    both.ours("xdotool", "type", "Made by ours");
    await both.click("workspace-label-swatch-emerald");
    await look("written");
    await both.click(`${create}-submit`);
    await look("made");
    await both.press("Escape", "Escape");

    await label("Needs review", "sky", true);
    await label("Urgent", "red", true);
    await label("A rather long label that does not fit", "amber", true);
    // The daemon keeps one that nobody has.
    await label("Later", "blue", true);
    await label("Later", "blue", false);
    await delay(500);
    await look("chips");
    await open();
    await look("several");
    await both.click("workspace-label-picker-row-Later");
    await look("chosen");
    await both.press("Escape", "Escape");

    await both.resize({ width: 390, height: 800 });
    await both.page.getByTestId("menu-button").first().click();
    both.ours("xdotool", "mousemove", "46", "46", "click", "1");
    await delay(1_000);
    await look("phone");
    await both.click(`sidebar-workspace-kebab-${key}`);
    // Paseo's sheet has one more row below it, which is not in ours yet.
    const { x, y } = await both.point(item("labels"));
    await both.page.mouse.click(x, y);
    both.ours("xdotool", "mousemove", String(x * 2), String((y + 44) * 2), "click", "1");
    await look("phone-labels");
    await both.click(create);
    await look("phone-new");
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
