// Takes pictures of the panel about a worktree's setup in Paseo's web app, and writes down what is in them. The setups
// are made up, and told in place of the daemon, so nothing is run.
// `paseo-workspaces-view/examples/worktree-setup-pictures.rs` draws the same in the port.
//
//   node worktree-setup-pictures.ts <folder> [pattern of names]

import { writeFileSync } from "node:fs";
import path from "node:path";
import { withChats } from "./original-chat.ts";
import { THEMES } from "./picture-themes.ts";
import { setups } from "./worktree-setups.ts";

const PORT = 47_650;
const [folder, only = ""] = process.argv.slice(2);
if (!folder) throw new Error("say where the pictures go");
writeFileSync(path.join(folder, "worktree-setups.json"), JSON.stringify(setups));

const seen = (page: any, id: string) => page.getByTestId(id).filter({ visible: true });
const row = (at: number) => (page: any) => seen(page, "workspace-setup-panel").getByRole("button").nth(at);
interface Case {
  shows?: string;
  act?: (page: any) => Promise<void>;
  isPhone?: boolean;
  /** Its daemon can't tell of setups. */
  isOld?: boolean;
  /** What the daemon answers to "Run setup". */
  runs?: "never" | "fails";
}
const cases: Record<string, Case> = {
  ...Object.fromEntries(Object.keys(setups).map((name) => [name, {}])),
  "all-open": { shows: "completed", act: async (page) => { for (const at of [0, 1]) await row(at)(page).click(); } },
  closed: { shows: "completed", act: (page) => row(2)(page).click() },
  old: { shows: "waiting", isOld: true },
  starting: { shows: "blocked", runs: "never", act: (page) => page.getByRole("button", { name: "Run setup" }).click() },
  "not-started": { shows: "blocked", runs: "fails", act: (page) => page.getByRole("button", { name: "Run setup" }).click() },
  phone: { shows: "failed", isPhone: true },
  "phone-blocked": { shows: "blocked", isPhone: true },
};

/** Stands between the app and the daemon. */
function between(socket: any, { shows, isOld, runs }: Case & { shows: string }) {
  const server = socket.connectToServer();
  const status = (setups[shows] as any)?.status ?? "running";
  server.onMessage((sent: any) => {
    if (typeof sent !== "string") return socket.send(sent);
    const told = JSON.parse(sent, function (key, value) {
      if (key === "features" && value && isOld) delete value.workspaceSetupObservation;
      if (value && typeof value === "object" && "workspaceKind" in value) value.setupStatus = status;
      return value;
    });
    socket.send(JSON.stringify(told));
  });
  socket.onMessage((sent: any) => {
    const request = typeof sent === "string" ? JSON.parse(sent).message : undefined;
    const { requestId, workspaceId } = request ?? {};
    const answer = (type: string, payload: object) =>
      socket.send(JSON.stringify({ type: "session", message: { type, payload: { requestId, workspaceId, ...payload } } }));
    if (request?.type === "workspace.setup.subscribe.request")
      return answer("workspace.setup.subscribe.response", { subscriptionId: "made-up", snapshot: setups[shows] });
    if (request?.type === "workspace.setup.run.request")
      return runs === "fails" ? answer("workspace.setup.run.response", { started: false, error: "The setup is running already" }) : undefined;
    if (request?.type !== "fetch_workspaces_request") return server.send(sent);
    // The app knows the workspaces from before the reload, and asks only for what is new.
    delete request.sync;
    server.send(JSON.stringify({ type: "session", message: request }));
  });
}

await withChats({ one: "Hello" }, async (open) => {
  for (const theme of THEMES) {
    for (const [name, one] of Object.entries(cases)) {
      if (!new RegExp(only).test(name)) continue;
      const size = one.isPhone ? { width: 390, height: 844 } : { width: 900, height: 800 };
      const page = await open("one", { theme, size });
      await page.routeWebSocket(/./, (socket: any) => between(socket, { shows: name, ...one }));
      await page.reload();
      await page.waitForTimeout(3000);
      await seen(page, "workspace-header-menu-trigger").click();
      await seen(page, "workspace-header-show-setup").click();
      await seen(page, "workspace-setup-panel").waitFor();
      await page.waitForTimeout(700);
      await one.act?.(page);
      await page.mouse.move(5, size.height - 5);
      await page.waitForTimeout(700);
      await page.screenshot({ path: path.join(folder, `${name}-${theme}-original.png`) });
      const boxes = await page.evaluate(() =>
        [...document.querySelectorAll('[data-testid^="workspace-setup-panel"], [data-testid^="workspace-setup-panel"] *')]
          .map((element) => [element, element.getBoundingClientRect()] as const)
          .filter(([, box]) => box.width > 1)
          .map(([element, box]) => `${element.getAttribute("data-testid") ?? element.tagName} ${box.x},${box.y} ${box.width}x${box.height} ${element.childElementCount ? "" : JSON.stringify(element.textContent?.slice(0, 30))}`));
      writeFileSync(path.join(folder, `${name}-${theme}.txt`), `${boxes.join("\n")}\n`);
      await page.evaluate(() => localStorage.clear());
      await page.close();
    }
  }
}, PORT);
