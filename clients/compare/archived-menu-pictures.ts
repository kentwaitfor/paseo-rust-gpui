// Opens the menu with the archived agents of a workspace in the original app, saves pictures and writes down where
// everything is. The example `archived-menu-pictures` of paseo-workspaces-view draws ours with the same names.
//
//   node archived-menu-pictures.ts <folder>

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { places, withArchivedAgents } from "./archived-agents.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node archived-menu-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

await withArchivedAgents(async (_, open) => {
  for (const [name, archived] of [["some", 6], ["none", 0]] as const) {
    for (const theme of ["light", "dark"]) {
      const page = await open({ theme, size: { width: 1200, height: 800 }, archived });
      const seen = (id: string) => page.getByTestId(id).filter({ visible: true }).first();
      await seen("workspace-header-menu-trigger").click();
      await seen("workspace-header-archived-agents").hover();
      await page.waitForTimeout(600);
      await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`) });
      const inside = ':is([role="menu"], [data-testid^="workspace-header"])';
      await writeFile(path.join(folder, `${name}-${theme}.txt`), await places(page, inside, { x: 0, y: 0 }));
      await page.context().close();
    }
  }
});
