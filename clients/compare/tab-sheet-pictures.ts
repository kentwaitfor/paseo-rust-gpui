// Opens a file and a subagent in the sheet of the original app, in a window as narrow as a phone, saves pictures and
// writes down where everything is. The Rust client has to look the same: see `tab-sheet-pictures.rs` and the tests of
// `paseo-tab-sheets-view`. No window opens, and no provider starts.
//
//   node tab-sheet-pictures.ts <folder>

import { mkdir, writeFile } from "node:fs/promises";
import { writeFileSync } from "node:fs";
import path from "node:path";
import { places } from "./archived-agents.ts";
import { withChats } from "./original-chat.ts";

const [folder] = process.argv.slice(2);
if (!folder) throw new Error("Usage: node tab-sheet-pictures.ts <folder>");
await mkdir(folder, { recursive: true });

const size = { width: 390, height: 844 };
const clip = { x: 0, y: 0, ...size };
const CHILD = "A subagent with a title that is too long for the header";
const seen = (page: any, name: string) => page.getByTestId(name).filter({ visible: true }).last();
const LOOKS: Record<string, (page: any) => Promise<unknown>> = {
  file: (page) => page.getByText("linked.ts:3", { exact: true }).click(),
  menu: async (page) => {
    await LOOKS.file!(page);
    await page.waitForTimeout(1000);
    await seen(page, "sheet-file-menu-trigger").click();
  },
  subagent: async (page) => {
    await seen(page, "subagents-track-header").click();
    await page.waitForTimeout(1000);
    await page.getByText(CHILD).last().click();
  },
};

await withChats(
  { linked: "Look at `linked.ts:3`." },
  async (open) => {
    for (const [name, act] of Object.entries(LOOKS)) {
      for (const theme of ["light", "dark"]) {
        const page = await open("linked", { theme, size });
        await act(page);
        await page.waitForTimeout(1500);
        await page.screenshot({ path: path.join(folder, `${name}-${theme}.png`) });
        const sheet = '[data-testid^="sheet-"]';
        await writeFile(path.join(folder, `${name}-${theme}.txt`), await places(page, sheet, clip));
        await page.close();
      }
    }
  },
  47_631,
  (repo) => writeFileSync(path.join(repo, "linked.ts"), "one\ntwo\nthree\n"),
  async (client, repo) => {
    const { entries } = await client.fetchAgents();
    const parent = entries[0].agent;
    const place = { cwd: repo, workspaceId: parent.workspaceId, title: CHILD };
    const labels = { "paseo.parent-agent-id": parent.id };
    await client.createAgent({ ...place, provider: "mock", modeId: "load-test", model: "e2e-fast-stream", labels });
  },
);
