// Opens a new tab in the original app, saves pictures and writes down where everything is. The Rust client has to look
// the same: see `new-tab-pictures.rs` and the tests of `paseo-new-tab-view`. No window opens, and no provider starts.
//
//   node new-tab-pictures.ts <folder>

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { places, withArchivedAgents } from "./archived-agents.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node new-tab-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

const PROFILES = [
  { id: "htop", name: "htop", command: "htop" },
  { id: "claude", name: "Claude Code", command: "claude" },
];
const LOOKS: Record<string, { size: [number, number]; archived: number; profiles: number; act?: (page: any) => Promise<unknown> }> = {
  plain: { size: [1200, 800], archived: 0, profiles: 0 },
  all: { size: [1200, 800], archived: 4, profiles: 2 },
  two: { size: [1200, 800], archived: 2, profiles: 2, act: (page) => page.keyboard.press("ArrowUp") },
  low: { size: [900, 420], archived: 4, profiles: 2 },
  hovered: { size: [1200, 800], archived: 4, profiles: 2, act: (page) => seen(page, "archived-show-all").hover() },
  pencil: { size: [1200, 800], archived: 4, profiles: 2, act: (page) => seen(page, "edit-terminal-profiles").hover() },
};
const seen = (page: any, name: string) => page.getByTestId(`workspace-new-tab-${name}`).filter({ visible: true }).first();

await withArchivedAgents(async (client, open) => {
  for (const [name, { size: [width, height], archived, profiles, act }] of Object.entries(LOOKS)) {
    await client.patchDaemonConfig({ terminalProfiles: PROFILES.slice(0, profiles) });
    for (const theme of ["light", "dark"]) {
      const page = await open({ theme, size: { width, height }, archived });
      await page.keyboard.press("Control+t");
      await seen(page, "panel").waitFor();
      await page.waitForTimeout(1200);
      await act?.(page);
      await page.waitForTimeout(300);
      const clip = await seen(page, "panel").boundingBox();
      await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`), clip });
      const inside = '[data-testid="workspace-new-tab-panel"]';
      await writeFile(path.join(folder, `${name}-${theme}.txt`), await places(page, inside, clip));
      await page.context().close();
    }
  }
});
