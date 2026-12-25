// Shows made-up workspaces in the original app and writes down where everything in its list is. The Rust client has to
// put it in the same places: see paseo-workspaces-view/tests/places.rs. Needs `npm ci` in parity. No window opens.
//
//   node measure-workspaces.mjs <file> [--pictures <folder>] [--browser <program>]

import { mkdir, mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

import { Daemon, originalDaemon } from "../../parity/src/daemon.ts";
import { PROVIDERS_OFF } from "../../parity/src/programs.ts";
import { sandboxed } from "../../parity/src/sandbox.ts";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { pictures: { type: "string" }, browser: { type: "string" } },
});
const [file] = positionals;

const NOW = Date.parse("2026-01-15T12:00:00Z");
const ago = (minutes) => new Date(NOW - minutes * 60_000).toISOString();

const project = (id, name) => ({
  projectId: id, projectDisplayName: name, projectCustomName: null, projectRootPath: `/work/${id}`, projectKind: "git",
});
const projects = [project("alpha", "owner/alpha"), project("beta", "beta"), project("empty", "A project without workspaces")];

let count = 0;
const workspace = (projectId, name, more = {}) => {
  const own = projects.find((project) => project.projectId === projectId);
  count += 1;
  return {
    id: `w${count}`, projectId, projectDisplayName: own?.projectDisplayName ?? "", projectCustomName: null,
    projectRootPath: own?.projectRootPath ?? "/work", workspaceDirectory: `/work/w${count}`, projectKind: "git",
    workspaceKind: "worktree", name, status: "done", statusEnteredAt: ago(count * 47), createdAt: ago(count), activityAt: null,
    archivingAt: null, pinnedAt: null, scripts: [], gitRuntime: null, githubRuntime: null, ...more,
  };
};
const change = (number, state, ...checks) => ({
  githubRuntime: {
    featuresEnabled: true, error: null, refreshedAt: null,
    pullRequest: {
      url: `https://github.com/owner/alpha/pull/${number}`, title: "A change", state: state === "merged" ? "closed" : state,
      baseRefName: "main", headRefName: "change", isMerged: state === "merged",
      checks: checks.map((status, index) => ({ name: `check ${index}`, status, url: null })),
    },
  },
});
const service = (health) => ({
  scripts: [{
    scriptName: "web", type: "service", hostname: "web.localhost", port: 3000, proxyUrl: null, lifecycle: "running", health,
    exitCode: null, terminalId: null,
  }],
});
const workspaces = [
  workspace("alpha", "Pinned with a pull request", { pinnedAt: ago(9), status: "attention", ...change(12, "open", "success"), ...service("healthy") }),
  workspace("alpha", "Pinned", { pinnedAt: ago(10), status: "running" }),
  workspace("alpha", "Asks something", { status: "needs_input" }),
  workspace("alpha", "Failed", { status: "failed", ...change(7, "closed", "failure", "success") }),
  workspace("alpha", "Failed in a folder", { status: "failed", workspaceKind: "directory", ...service("unhealthy") }),
  workspace("alpha", "Works on something with a name that is much too long for the sidebar", {
    status: "running", ...change(1234, "open", "success", "pending", "pending", "pending"),
  }),
  workspace("alpha", "Waits", { status: "waiting", waitingOn: 2, heartbeatCount: 1 }),
  workspace("alpha", "Ready", { status: "attention", ...change(3, "merged") }),
  workspace("alpha", "Leaves", { archivingAt: ago(0) }),
  ...Array.from({ length: 9 }, (_, index) => workspace("beta", `Workspace ${index + 1}`)),
  workspace(null, "Without a project", { heartbeatCount: 3 }),
];

const WIDE = { width: 1200, height: 1500 };
const PHONE = { width: 390, height: 1800 };
/** The app names a project after its daemon, too. */
const inList = (id) => JSON.stringify(["srv_parity", id]);
/** `press` names what is clicked first. The last one that names a workspace opens it. */
const looks = [
  { name: "projects", size: WIDE },
  { name: "projects-phone", size: PHONE },
  { name: "closed", size: WIDE, press: [`sidebar-project-row-${inList("alpha")}`, `sidebar-project-show-more-${inList("beta")}`] },
  { name: "closed-phone", size: PHONE, press: [`sidebar-project-row-${inList("alpha")}`, "sidebar-no-project-group-header"] },
  { name: "closed-sections", size: WIDE, press: ["sidebar-pinned-section-header", "sidebar-workspaces-section-header"] },
  { name: "closed-sections-phone", size: PHONE, press: ["sidebar-workspaces-section-header", "sidebar-pinned-section-header"] },
  { name: "states", size: WIDE, grouping: "status" },
  { name: "states-phone", size: PHONE, grouping: "status", press: ["sidebar-status-group-needs_input"] },
  { name: "flat", size: WIDE, grouping: "none" },
  { name: "flat-phone", size: PHONE, grouping: "none" },
  { name: "nothing", size: WIDE, isEmpty: true },
  { name: "nothing-phone", size: PHONE, isEmpty: true },
];

// Before the daemon, which would run on if there is no browser.
const { chromium } = createRequire(path.join(import.meta.dirname, "../../parity/package.json"))("playwright");
const browser = await chromium.launch({ executablePath: values.browser });
const home = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-client-test-"));
// Nobody's account may be used.
await mkdir(path.join(home, ".paseo"));
await writeFile(path.join(home, ".paseo/config.json"), JSON.stringify({ version: 1, agents: { providers: PROVIDERS_OFF } }));
const daemon = await Daemon.start(sandboxed(originalDaemon()), {
  userHome: home, logFile: path.join(home, "daemon.log"), env: { PASEO_WEB_UI_ENABLED: "true" },
});
try {
  if (values.pictures) await mkdir(values.pictures, { recursive: true });
  const measured = await Promise.all(looks.map(measure));
  const places = measured.map((look) => JSON.stringify(look)).join(",\n    ");
  await writeFile(file, `{
  "now": ${NOW},
  "projects": ${JSON.stringify(projects)},
  "workspaces": [
    ${workspaces.map((own) => JSON.stringify(own)).join(",\n    ")}
  ],
  "looks": [
    ${places}
  ]
}
`);
} finally {
  await browser.close();
  await daemon.stop();
  await rm(home, { recursive: true, force: true });
}

async function measure({ name, size, press = [], grouping = "project", isEmpty = false }) {
  const { host } = new URL(daemon.url);
  const context = await browser.newContext({ viewport: size, deviceScaleFactor: 2, colorScheme: "dark" });
  const page = await context.newPage();
  await page.clock.setFixedTime(NOW);
  await page.addInitScript((grouping) => {
    localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: "2026-01-01T00:00:00Z" }));
    localStorage.setItem("sidebar-view", JSON.stringify({ state: { groupMode: grouping }, version: 8 }));
  }, grouping);
  // Only the workspaces are made up. The daemon answers everything else.
  await page.routeWebSocket(/.*/, (own) => {
    const server = own.connectToServer();
    server.onMessage((text) => own.send(typeof text === "string" && !isEmpty ? madeUp(text) : text));
  });
  await page.goto(`http://${host}/`);
  if (size === PHONE) await page.getByTestId("menu-button").first().click();
  await page.getByTestId("sidebar-workspaces-section-header").waitFor();
  await page.getByTestId(isEmpty ? "sidebar-project-empty-state" : "sidebar-pinned-section").waitFor();
  for (const id of press) await page.getByTestId(id).click();
  await page.mouse.move(size.width - 1, size.height - 1);
  await page.waitForTimeout(1000);
  if (values.pictures) await page.screenshot({ path: path.join(values.pictures, `${name}.png`) });
  const places = await page.evaluate(() => {
    const list = document.querySelector('[data-testid$="-list-scroll"]');
    const all = [...list.querySelectorAll("[data-testid]")].map((element) => {
      const { x, y, width, height } = element.getBoundingClientRect();
      return [element.dataset.testid, [x, y, width, height]];
    });
    const isAlone = ([name]) => all.filter(([other]) => other === name).length === 1;
    return Object.fromEntries(all.filter(isAlone));
  });
  await context.close();
  return { name, size: [size.width, size.height], press, grouping, isEmpty, places };
}

function madeUp(text) {
  const { type, message } = JSON.parse(text);
  const payload = message?.payload;
  if (message?.type === "project.list.response") payload.projects = projects;
  else if (message?.type === "fetch_workspaces_response") Object.assign(payload, { entries: workspaces, emptyProjects: [projects[2]] });
  else return text;
  return JSON.stringify({ type, message });
}
