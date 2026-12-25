import type { Page } from "playwright";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import type { World } from "../world.ts";
import { type Seeded, seedApproval } from "./seed.ts";

export interface Screen {
  name: string;
  /** What must be on the daemon: nothing, or the seeded project. */
  needs: "empty" | "seeded";
  /** A first run shows the welcome steps. Every other screen starts after them. */
  firstRun?: boolean;
  /** Adds what only this screen and those after it have on the daemon. */
  prepare?(world: World, client: DaemonClient, seeded: Seeded): Promise<void>;
  path(seeded: Seeded): string;
  /** Playwright selector of something that shows the screen has arrived. */
  ready: string;
  /** The phone layout shows the same thing on another screen. */
  wideOnly?: boolean;
  /** The agent whose running time is on the screen. */
  agent?: keyof Seeded;
  /**
   * Test IDs to click in the desktop app, which opens a new workspace instead of this address.
   */
  desktopClicks?: string[];
  /** Extra steps after the screen is there. */
  act?(page: Page): Promise<void>;
}

const HOST = "/h/srv_parity";
const agent = (id: keyof Seeded) => (seeded: Seeded) => `${HOST}/agent/${seeded[id]}`;
const id = (testId: string) => `[data-testid="${testId}"]`;

async function showExplorer(page: Page): Promise<void> {
  const toggle = page.getByTestId("workspace-explorer-toggle").filter({ visible: true }).first();
  await toggle.waitFor();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
}

/** Changed lines are drawn on a canvas, so there is no text to wait for. */
async function diffPainted(page: Page): Promise<void> {
  await page.waitForFunction(() =>
    [...document.querySelectorAll<HTMLCanvasElement>('[data-testid="git-diff-canvas-root"] canvas')].some(
      (canvas) => {
        if (canvas.width === 0 || canvas.height === 0) return false;
        const pixels = canvas.getContext("2d")?.getImageData(0, 0, canvas.width, canvas.height).data;
        const colors = new Set(pixels && new Uint32Array(pixels.buffer));
        return colors.size > 10;
      },
    ),
  );
}

const settings = (section: string): Screen => ({
  name: `settings-${section}`,
  needs: "seeded",
  path: () => `/settings/${section}`,
  desktopClicks: ["sidebar-settings", `settings-section-${section}`],
  ready: `text=/^${section}$/i`,
});

const hostSettings = (section: string): Screen => ({
  name: `settings-host-${section}`,
  needs: "seeded",
  path: () => `/settings/hosts/srv_parity/${section}`,
  ready: `text=/^${section}$/i`,
});

export const screens: Screen[] = [
  { name: "welcome", needs: "empty", firstRun: true, path: () => "/", ready: id("onboarding-modal") },
  { name: "no-projects", needs: "empty", path: () => "/", ready: id("message-input-root") },
  { name: "new-workspace", needs: "seeded", path: () => "/new", ready: id("message-input-root") },
  { name: "agent-reply", needs: "seeded", path: agent("replyAgentId"), ready: id("assistant-message") },
  { name: "agent-tools", needs: "seeded", path: agent("toolsAgentId"), ready: id("assistant-message") },
  { name: "agent-failed", needs: "seeded", path: agent("failedAgentId"), ready: id("user-message") },
  {
    name: "agent-plan",
    needs: "seeded",
    path: agent("planAgentId"),
    ready: id("permission-plan-card"),
    agent: "planAgentId",
  },
  {
    name: "agent-question",
    needs: "seeded",
    path: agent("questionAgentId"),
    ready: id("question-form-card"),
    agent: "questionAgentId",
  },
  {
    name: "changes",
    needs: "seeded",
    path: agent("replyAgentId"),
    ready: id("workspace-explorer-toggle"),
    act: async (page) => {
      await showExplorer(page);
      // The phone layout opens straight into the changed lines. The wide one lists the files.
      if ((await page.evaluate(() => innerWidth)) < 600) await diffPainted(page);
      else {
        await page.getByText("main.txt").filter({ visible: true }).first().waitFor();
        // Paseo focuses the message box as well, but sometimes loses it again to the click above.
        await page.getByTestId("message-input-root").getByRole("textbox").focus();
      }
    },
  },
  {
    name: "diff",
    needs: "seeded",
    wideOnly: true,
    path: agent("replyAgentId"),
    ready: id("workspace-explorer-toggle"),
    act: async (page) => {
      await showExplorer(page);
      await page.getByText("main.txt").filter({ visible: true }).first().click();
      await diffPainted(page);
    },
  },
  {
    name: "terminal",
    needs: "seeded",
    path: ({ workspaceId, terminalId }) =>
      `${HOST}/workspace/${workspaceId}?open=${encodeURIComponent(`terminal:${terminalId}`)}`,
    ready: id("terminal-surface"),
    // An empty terminal is also a still picture, so wait for the text itself.
    act: async (page) => {
      await page.waitForFunction(() =>
        [2, 3].some((line) =>
          (window as any).__paseoTerminal?.buffer.active
            .getLine(line)
            ?.translateToString()
            .startsWith("failed 1"),
        ),
      );
    },
  },
  {
    name: "search",
    needs: "seeded",
    path: agent("replyAgentId"),
    ready: id("assistant-message"),
    act: async (page) => {
      await page.keyboard.press("ControlOrMeta+k");
      await page.getByTestId("command-center-panel").waitFor();
    },
  },
  {
    name: "schedules",
    needs: "seeded",
    path: () => "/schedules",
    ready: id("schedules-empty"),
    desktopClicks: ["sidebar-schedules"],
  },
  ...["general", "appearance", "shortcuts", "about"].map(settings),
  ...["providers", "terminals", "daemon"].map(hostSettings),
  {
    // The last one, because its agent is in the lists of all screens after it.
    name: "agent-approval",
    needs: "seeded",
    prepare: seedApproval,
    path: agent("approvalAgentId"),
    ready: id("permission-request-question"),
    agent: "approvalAgentId",
  },
];
