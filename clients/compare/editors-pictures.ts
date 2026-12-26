// Takes pictures of the button of Paseo's app that opens a workspace in an editor. The app only has editors in its
// desktop app, so this gives the web app a made-up one with all logos. Nothing is opened.
// `paseo-editors-view/examples/editors-pictures.rs` draws the same in the port.
//
//   node editors-pictures.ts <folder with the logos> <folder for the pictures>

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { withChats } from "./original-chat.ts";

const PORT = 47_640;
const [logos, folder] = process.argv.slice(2);
if (!logos || !folder) throw new Error("say where the logos are and where the pictures go");
mkdirSync(folder, { recursive: true });

const logo = (name: string) => ({
  kind: "image",
  dataUrl: `data:image/png;base64,${readFileSync(path.join(logos, `${name}.png`)).toString("base64")}`,
});
const symbol = (name: string) => ({ kind: "symbol", name });
const targets = [
  ["cursor", "Cursor", logo("cursor")],
  ["trae", "Trae", symbol("terminal")],
  ["vscode", "VS Code", logo("vscode")],
  ["zed", "Zed", logo("zed")],
  ["antigravity", "Antigravity", logo("antigravity")],
  ["android-studio", "Android Studio", logo("android-studio")],
  ["xcode", "Xcode", logo("xcode")],
  ["webstorm", "WebStorm", logo("webstorm")],
  ["finder", "Finder", logo("finder")],
  ["file-manager", "Files", symbol("folder")],
].map(([id, label, icon]) => ({ id, label, icon, kind: "editor" }));

/** Runs in the page, before the app. */
function pretend(targets: object[]) {
  const status = { serverId: "srv_parity", status: "running", desktopManaged: false, home: "", version: "0.22.4" };
  const answers: Record<string, unknown> = { desktop_daemon_status: status };
  const never = () => new Promise(() => {});
  (window as any).paseoDesktop = {
    platform: "linux",
    invoke: (command: string) => (command in answers ? Promise.resolve(answers[command]) : never()),
    editor: { listTargets: async () => targets, openTarget: never },
  };
}

const seen = (page: any, id: string) => page.getByTestId(id).filter({ visible: true }).first();
const FIRST = "workspace-open-in-editor-primary";
const ARROW = "workspace-open-in-editor-caret";
const cases: Record<string, (page: any) => Promise<void>> = {
  plain: async () => {},
  hover: (page) => seen(page, FIRST).hover(),
  "arrow-hover": (page) => seen(page, ARROW).hover(),
  open: (page) => seen(page, ARROW).click(),
  "open-hover": async (page) => {
    await seen(page, ARROW).click();
    await seen(page, "workspace-open-in-editor-item-zed").hover();
  },
  wanted: async (page) => {
    await seen(page, ARROW).click();
    await seen(page, "workspace-open-in-editor-item-github").click();
    await page.waitForTimeout(500);
    await seen(page, ARROW).click();
  },
  opening: (page) => seen(page, FIRST).click(),
};

/** The app shows the page of the branch if it knows the host. Git can't reach it. */
function onGitHub(repo: string) {
  const git = (...rest: string[]) => execFileSync("git", rest, { cwd: repo });
  git("config", "http.proxy", "http://127.0.0.1:1");
  git("remote", "add", "origin", "https://github.com/me/app.git");
}

async function take(open: any) {
  for (const theme of ["light", "dark"]) {
    for (const [name, act] of Object.entries(cases)) {
      const page = await open("one", { theme, size: { width: 1200, height: 800 } });
      await page.addInitScript(pretend, targets);
      await page.reload();
      await seen(page, FIRST).waitFor();
      await page.waitForTimeout(1500);
      await page.mouse.move(600, 400);
      await act(page);
      await page.waitForTimeout(900);
      await page.screenshot({ path: path.join(folder!, `${name}-${theme}-original.png`) });
      const boxes = await page.evaluate(() =>
        [...document.querySelectorAll('[data-testid^="workspace-open-in-editor"]')].map((element) => {
          const { x, y, width, height } = element.getBoundingClientRect();
          return `${element.getAttribute("data-testid")} ${x},${y} ${width}x${height}`;
        }),
      );
      writeFileSync(path.join(folder!, `${name}-${theme}.txt`), `${boxes.join("\n")}\n`);
      await page.evaluate(() => localStorage.clear());
      await page.close();
    }
  }
}

await withChats({ one: "Hello" }, take, PORT, onGitHub);
