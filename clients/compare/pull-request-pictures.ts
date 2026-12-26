// Takes pictures of the panel of a pull request in Paseo's web app, and writes down what is in them. The pull requests
// are made up, and answered in place of the daemon, so no host of code is asked.
// `paseo-pull-request-view/examples/pull-request-pictures.rs` draws the same in the port.
//
//   node pull-request-pictures.ts <folder> [pattern of names]

import { writeFileSync } from "node:fs";
import path from "node:path";
import { change } from "./changed-repo.ts";
import { withChats } from "./original-chat.ts";
import { pullRequests } from "./pull-requests.ts";

const PORT = 47_640;
const [folder, only = ""] = process.argv.slice(2);
if (!folder) throw new Error("say where the pictures go");

const now = Date.now();
const all = pullRequests(now);
writeFileSync(path.join(folder, "pull-requests.json"), JSON.stringify({ now, all }));

const seen = (page: any, id: string) => page.getByTestId(id).filter({ visible: true });
const click = (id: string, at = 0) => (page: any) => seen(page, id).nth(at).click();
const nothing = async () => {};
interface Case {
  shows?: keyof typeof all;
  act?: (page: any) => Promise<void>;
  /** In place of answers. That of the pull request itself is only missing after the page was loaded anew, as the tab
   *  does not come without it. */
  waits?: "status" | "activity";
  fails?: boolean;
  isPhone?: boolean;
}
const cases: Record<string, Case> = {
  open: {},
  "header-hover": { act: (page) => seen(page, "pr-pane-title").hover() },
  "view-hover": { act: (page) => seen(page, "pr-pane-view-pr").hover() },
  "checks-hover": { act: (page) => seen(page, "pr-pane-check-summary").hover() },
  "check-hover": { act: (page) => seen(page, "pr-pane-check-row").first().hover() },
  "checks-closed": { act: click("pr-pane-check-summary") },
  "group-closed": { act: (page) => seen(page, "pr-pane-check-group-failure").getByRole("button").first().click() },
  "activity-closed": { act: (page) => page.getByRole("button", { name: "Activity", exact: true }).filter({ visible: true }).click() },
  dragged: {
    act: async (page) => {
      const { x, y } = await seen(page, "pr-pane-split-handle").boundingBox();
      await page.mouse.move(x + 100, y);
      await page.mouse.down();
      await page.mouse.move(x + 100, y - 100, { steps: 5 });
      await page.mouse.move(x + 100, y - 240, { steps: 5 });
      await page.waitForTimeout(300);
    },
  },
  "card-hover": { act: (page) => seen(page, "pr-pane-activity-row").first().hover({ position: { x: 100, y: 60 } }) },
  "card-closed": { act: (page) => seen(page, "pr-pane-activity-row").first().click({ position: { x: 100, y: 18 } }) },
  menu: {
    act: async (page) => {
      const row = seen(page, "pr-pane-activity-row").first();
      await row.hover({ position: { x: 100, y: 60 } });
      await row.getByLabel("Comment actions").click();
    },
  },
  reviews: { act: (page) => seen(page, "pr-pane-activity-row").nth(1).evaluate((row: any) => row.scrollIntoView({ block: "start" })) },
  "review-closed": {
    act: async (page) => {
      await seen(page, "pr-pane-activity-row").nth(1).click({ position: { x: 200, y: 18 } });
      await seen(page, "pr-pane-activity-row").nth(1).evaluate((row: any) => row.scrollIntoView({ block: "start" }));
    },
  },
  threads: { act: (page) => seen(page, "pr-pane-activity-row").last().evaluate((row: any) => row.scrollIntoView({ block: "end" })) },
  "threads-open": {
    act: async (page) => {
      await seen(page, "pr-pane-activity-row").nth(3).click({ position: { x: 100, y: 18 } });
      await seen(page, "pr-pane-activity-row").last().evaluate((row: any) => row.scrollIntoView({ block: "end" }));
    },
  },
  draft: { shows: "draft" },
  merged: { shows: "merged" },
  closed: { shows: "closed" },
  gitlab: { shows: "gitlab" },
  loading: { waits: "status" },
  "activity-loading": { waits: "activity" },
  failed: { fails: true },
  phone: { isPhone: true },
  "phone-gitlab": { isPhone: true, shows: "gitlab" },
};

const SEEN = ["pr-", "pull-request", "skeleton"].map((start) => `[data-testid^="${start}"]`).join();

await withChats({ one: "Hello" }, async (open) => {
  for (const theme of ["light", "dark"]) {
    for (const [name, { shows = "open", act = nothing, waits, fails, isPhone = false }] of Object.entries(cases)) {
      if (!new RegExp(only).test(name)) continue;
      const { forge, status, items, pipeline } = all[shows] as any;
      let isAnew = false;
      const answer = (request: any): [string, object] | undefined => {
        const { type, cwd } = request;
        const never: [string, object] = ["pong", {}];
        switch (type) {
          case "checkout_pr_status_request": {
            if (isAnew && waits === "status") return never;
            const error = isAnew && fails ? { code: "UNKNOWN", message: "It did not work" } : null;
            return ["checkout_pr_status_response", { cwd, forge, status: error ? null : { forge, ...status }, githubFeaturesEnabled: true, authState: "authenticated", error }];
          }
          case "pull_request_timeline_request":
            if (waits === "activity") return never;
            return ["pull_request_timeline_response", { cwd, prNumber: status.number, items, truncated: false, error: null, githubFeaturesEnabled: true }];
          case "checkout.forge.get_check_details.request":
            return ["checkout.forge.get_check_details.response", { cwd, checkRunId: 77, success: true, error: null, details: { checkRunId: 77, name: "Pipeline", pipeline } }];
        }
      };
      const size = isPhone ? { width: 390, height: 844 } : { width: 1200, height: 900 };
      const page = await open("one", { theme, size, answer });
      if (isPhone || !(await seen(page, "workspace-explorer-sidebar").first().isVisible())) {
        await seen(page, "workspace-explorer-toggle").first().click();
        await page.waitForTimeout(1200);
      }
      await page.waitForTimeout(800);
      const tab = seen(page, "workspace-tab-pull_request").first();
      if (!(await tab.isVisible())) {
        await seen(page, "workspace-new-tab-button").last().click();
        await seen(page, "workspace-new-tab-menu-pull-request").first().click();
      } else await tab.click();
      await page.waitForTimeout(900);
      if (waits === "status" || fails) {
        isAnew = true;
        await page.reload();
        await page.waitForTimeout(4000);
      }
      await act(page);
      await page.waitForTimeout(700);
      await page.screenshot({ path: path.join(folder, `${name}-${theme}-original.png`) });
      if (name === "dragged") await page.mouse.up();
      const boxes = await page.evaluate((what: string) =>
        [...document.querySelectorAll(what)]
          .map((element) => [element, element.getBoundingClientRect()] as const)
          .filter(([, box]) => box.width > 0)
          .map(([element, box]) => `${element.getAttribute("data-testid")} ${box.x},${box.y} ${box.width}x${box.height}`), SEEN);
      writeFileSync(path.join(folder, `${name}-${theme}.txt`), `${boxes.join("\n")}\n`);
      await page.evaluate(() => localStorage.clear());
      await page.close();
    }
  }
}, PORT, change);
