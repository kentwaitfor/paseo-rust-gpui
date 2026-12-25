// Draws the sheet for adding a project in Paseo's web app and in ours, both with the original daemon, and saves the
// pictures side by side, with the places of the original's elements. `side-by-side.ts` tells what it needs.
//
//   node adding-pictures.ts <folder for the pictures>
//
// Paseo finds no real provider, and a stand-in answers for `gh`.

import { existsSync } from "node:fs";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import { originalDaemon } from "../../parity/src/daemon.ts";
import { withoutProviders } from "../../parity/src/programs.ts";
import { World, worldFolder } from "../../parity/src/world.ts";
import { SideBySide } from "./side-by-side.ts";

const [folder] = parseArgs({ allowPositionals: true }).positionals;
if (!folder) throw new Error("Usage: node adding-pictures.ts <folder>");

const repository = (id: string, name: string, description: string, isPrivate: boolean) => {
  const fullName = `parity/${name}`;
  const url = `https://github.com/${fullName}`;
  const updatedAt = "2026-01-01T00:00:00Z";
  return { id, name, fullName, nameWithOwner: fullName, description, isPrivate, updatedAt, url, sshUrl: `git@github.com:${fullName}.git` };
};
const repositories = [
  repository("1", "alphabet", "All letters", false),
  repository("2", "secret-letters", "A description that is much longer than a row of this list has space for, so that it is cut off", true),
  repository("3", "no-words", "", false),
];
const GH = `#!/bin/sh
case "$1 $2" in
  "repo list" | "search repos") cat <<'END'
${JSON.stringify(repositories)}
END
  ;;
  "config get") echo https ;;
esac
`;

const programs = path.join(await worldFolder("adding-programs"));
await mkdir(programs, { recursive: true });
await writeFile(path.join(programs, "gh"), GH, { mode: 0o755 });
const env = { PASEO_WEB_UI_ENABLED: "1", PATH: `${programs}:${withoutProviders("/usr/bin:/bin")}` };
const world = await World.create(originalDaemon(), "adding", env);
const undo: (() => unknown)[] = [() => world.dispose()];
try {
  for (const name of ["alphabet", "alpine/hut", "projects/alpha", "projects/beta", "projects/gamma", "projects/delta"]) {
    await mkdir(path.join(world.root, "home", name), { recursive: true });
  }
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  if (!workspace) throw new Error("The test project did not open");

  const both = await SideBySide.open(world, workspace.id, folder, { width: 1200, height: 800 });
  undo.push(() => both.close());
  const { page } = both;
  const parts = '[data-testid^="add-project-flow"], [role="dialog"]';
  const look = (name: string) => both.look(name, parts);
  const click = (id: string) => both.click(id);
  const type = (text: string) => both.type(text);
  const press = (original: string, ours: string) => both.press(original, ours);

  await click("sidebar-add-project");
  await look("existing");
  await type("alp");
  await look("existing-found");
  await press("ArrowDown", "Down");
  await look("existing-second");
  await press("Control+a", "ctrl+a");
  await type("zzz");
  await look("existing-nothing");
  await click("add-project-flow-tab-clone");
  await look("clone");
  await press("ArrowDown", "Down");
  await look("clone-second");
  await click("add-project-flow-location");
  await look("clone-locations");
  await press("Escape", "Escape");
  await click("add-project-flow-tab-new-folder");
  await look("folder");
  await type("a/b");
  await look("folder-wrong");
  await press("Escape", "Escape");
  await both.resize({ width: 390, height: 800 });
  // On a phone the original has it in the sheet with more actions.
  for (const id of ["menu-button", "sidebar-more", "sidebar-add-project"]) {
    await page.getByTestId(id).first().click();
    await delay(700);
  }
  both.ours("xdotool", "key", "ctrl+o");
  await delay(700);
  // The original moves the sheet up for a keyboard that is not there, so only keys fit both.
  await type("alp");
  await look("narrow-existing");
  await press("Control+2", "ctrl+2");
  await look("narrow-clone");
  await press("Control+3", "ctrl+3");
  await look("narrow-folder");
  // Ours can also do it.
  both.ours("xdotool", "type", "made-by-ours");
  both.ours("xdotool", "key", "Return");
  await delay(3_000);
  both.ours("import", "-window", "root", path.join(folder, "added-ours.png"));
  if (!existsSync(path.join(world.root, "made-by-ours"))) throw new Error("Our app did not make the project");
} finally {
  for (const step of undo.reverse()) await step();
}
