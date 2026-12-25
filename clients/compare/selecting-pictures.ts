// Picks out several workspaces of the sidebar and archives them, in Paseo's web app and in ours, and saves the pictures
// side by side. `side-by-side.ts` tells what it needs.
//
//   node selecting-pictures.ts <folder for the pictures>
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
if (!folder) throw new Error("Usage: node selecting-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "selecting", env);
try {
  // Without it, Paseo offers to set one up at the end of the sidebar, which ours does not yet.
  await writeFile(path.join(world.repo, "paseo.json"), JSON.stringify({ worktree: { setup: ["true"] } }));
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const ids = [workspace.id];
  for (const title of ["Second", "Third", "Fourth", "Fifth", "Sixth"]) {
    const source = { kind: "directory", path: world.repo, projectId: workspace.projectId } as const;
    const made = await client.createWorkspace({ source, title });
    if (!made.workspace) throw new Error("A workspace was not made");
    ids.push(made.workspace.id);
  }
  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const parts = '[data-testid^="sidebar-workspace-"], [data-testid^="workspace-"], [role="menu"]';
    const look = (name: string) => both.look(name, parts);
    const row = (at: number) => `sidebar-workspace-row-srv_parity:${ids[at]}`;
    const item = (what: string, at: number) => `sidebar-workspace-menu-${what}-srv_parity:${ids[at]}`;
    const range = async (at: number) => {
      await both.page.keyboard.down("Shift");
      both.ours("xdotool", "keydown", "shift");
      await both.click(row(at));
      await both.page.keyboard.up("Shift");
      both.ours("xdotool", "keyup", "shift");
    };
    // Both apps have one daemon, so each archives others.
    const archive = async (originals: number[], ours: number[]) => {
      const place = async (id: string) => {
        const box = await both.page.getByTestId(id).first().boundingBox();
        return [(box.x + box.width / 2) * 2, (box.y + box.height / 2) * 2].map((at) => String(Math.round(at)));
      };
      const places = await Promise.all(ours.map((at) => place(row(at))));
      for (const at of originals) await both.page.getByTestId(row(at)).click();
      for (const [x, y] of places) both.ours("xdotool", "mousemove", x as string, y as string, "click", "1");
      await delay(500);
      await look("two-of-them");
      await both.click("workspace-selection-archive");
      await look("archived");
    };

    await both.click(row(0), "right");
    await look("menu");
    await both.click(item("select", 0));
    await look("one");
    await range(3);
    await look("range");
    await both.point("workspace-selection-exit");
    await look("exit");
    await both.click(row(0));
    await both.click(row(1));
    await both.click(row(2));
    await both.click(row(3));
    await look("none");
    await both.press("Escape", "Escape");
    await look("over");
    await both.click(row(1), "right");
    await both.click(item("copy-path", 1));
    await range(1);
    await look("with-message");
    await both.click(row(1));
    await archive([1, 2], [3, 4]);
    await delay(6_000);

    await both.resize({ width: 390, height: 800 });
    await both.page.getByTestId("menu-button").first().click();
    both.ours("xdotool", "mousemove", "46", "46", "click", "1");
    await delay(1_000);
    await both.click(`sidebar-workspace-kebab-srv_parity:${ids[0]}`);
    await look("phone-menu");
    await both.click(item("select", 0));
    await look("phone");
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
