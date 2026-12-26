// Opens archived workspaces and brings one back, in Paseo's web app and in ours, and saves the pictures side by side.
// `side-by-side.ts` tells what it needs.
//
//   node archived-page-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider.

import { mkdir, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node archived-page-pictures.ts <folder>");

const env = { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") };
const world = await World.create(originalDaemon(), "archived-page", env);
try {
  // Without it, Paseo offers to set one up at the end of the sidebar, which ours does not yet.
  await writeFile(path.join(world.repo, "paseo.json"), JSON.stringify({ worktree: { setup: ["true"] } }));
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");
  const worktree = { worktreeSlug: "tree", branchName: "tree-branch" };
  const source = { kind: "worktree", cwd: world.repo, action: "branch-off", ...worktree } as const;
  const tree = (await client.createWorkspace({ source })).workspace;
  if (!tree) throw new Error("The worktree was not made");
  const lost = path.join(world.root, "lost");
  await mkdir(lost);
  const gone = (await client.openProject(lost)).workspace;
  if (!gone) throw new Error("The other project did not open");
  await client.archiveWorkspace(tree.id);
  await client.archiveWorkspace(gone.id);
  await rm(lost, { recursive: true });
  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  try {
    const look = (name: string) => both.look(name, '[data-testid^="workspace-"]');
    const open = async (name: string) => {
      await both.press("Control+y", "ctrl+y");
      await both.type(name);
      await both.look(`${name}-typed`, '[data-testid^="command-center"]');
      await both.press("Enter", "Return");
    };
    await both.click(`sidebar-workspace-row-srv_parity:${workspace.id}`);
    await open("lost");
    await look("lost");
    await open("tree");
    await look("tree");
    // Only ours asks for it. Paseo's page has to notice.
    both.ours("xdotool", "key", "Return");
    await look("back");
    // Another device takes it away while both show it.
    await client.archiveWorkspace(tree.id);
    await look("taken");
    await both.point("workspace-recovery-action");
    await look("pointed");
    await both.page.keyboard.press("Enter");
    await look("back-again");
    await client.archiveWorkspace(tree.id);
    await both.resize({ width: 400, height: 800 });
    await look("narrow");
  } finally {
    await both.close();
  }
} finally {
  await world.dispose();
}
