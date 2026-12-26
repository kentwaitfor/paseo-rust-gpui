// Opens the settings of the original app and writes down where everything in them is. The Rust client has to put it in
// the same places: see paseo-settings-view/tests/places.rs. Needs `npm ci` in parity. No window opens.
//
//   node measure-settings.mjs <file> [--pictures <folder>] [--browser <program>] [--only project,project-phone]
//
// With --only, the other looks in the file stay as they are.

import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { Daemon, originalDaemon } from "../../parity/src/daemon.ts";
import { PROVIDERS_OFF } from "../../parity/src/programs.ts";
import { sandboxed } from "../../parity/src/sandbox.ts";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { pictures: { type: "string" }, browser: { type: "string" }, only: { type: "string" } },
});
const [file] = positionals;

const WIDE = { width: 1200, height: 1500 };
const PHONE = { width: 390, height: 1800 };
const looks = [
  { name: "root-phone", size: PHONE, page: "" },
  ...["general", "appearance", "sidebar", "chat", "notifications", "about"].flatMap((page) => [
    { name: page, size: WIDE, page: `/${page}` },
    { name: `${page}-phone`, size: PHONE, page: `/${page}` },
  ]),
  ...["hosts", "host"].flatMap((name) => [
    { name, size: WIDE, page: "/hosts" },
    { name: `${name}-phone`, size: PHONE, page: "/hosts" },
  ]),
  ...["projects", "project", "blank-project", "broken-project", "script"].flatMap((name) => [
    { name, size: WIDE, page: "/hosts/projects" },
    { name: `${name}-phone`, size: PHONE, page: "/hosts/projects" },
  ]),
  ...["tools", "tool-groups", "prompt", "skills"].flatMap((name) => [
    { name, size: WIDE, page: "/hosts/tools" },
    { name: `${name}-phone`, size: PHONE, page: "/hosts/tools" },
  ]),
  // They are more than fit into another window.
  ...["shortcuts", "shortcut-menu", "shortcut-recording"].flatMap((name) => [
    { name, size: { ...WIDE, height: 4600 }, page: "/shortcuts" },
    { name: `${name}-phone`, size: { ...PHONE, height: 6000 }, page: "/shortcuts" },
  ]),
  { name: "terminals", size: WIDE, page: "/hosts/terminals" },
  { name: "terminals-phone", size: PHONE, page: "/hosts/terminals" },
  // On a phone, the browser scrolls this one to its field in the middle of a movement.
  { name: "profile", size: WIDE, page: "/hosts/terminals" },
  ...["providers", "provider", "broken-provider", "add-model"].flatMap((name) => [
    { name, size: WIDE, page: "/hosts/providers" },
    { name: `${name}-phone`, size: PHONE, page: "/hosts/providers" },
  ]),
  ...["daemon", "resume"].flatMap((name) => [
    { name, size: WIDE, page: "/hosts/daemon" },
    { name: `${name}-phone`, size: PHONE, page: "/hosts/daemon" },
  ]),
];
/** What each project says about itself. The first one is a repository in which this is new. */
const files = {
  shop: JSON.stringify({
    worktree: { setup: ["npm ci", "npm run build"], teardown: "docker compose down" },
    scripts: { dev: { type: "service", command: "npm run dev", port: 3000 }, test: { command: "npm test" } },
    metadataGeneration: { branchName: { instructions: "Start with feat/ or fix/" } },
  }),
  blank: null,
  broken: "{",
};

const parity = createRequire(path.join(import.meta.dirname, "../../parity/package.json"));
const { chromium } = parity("playwright");
// Before the daemon, which would run on if there is no browser.
const browser = await chromium.launch({ executablePath: values.browser });
const home = await mkdtemp(path.join(await realpath(os.tmpdir()), "paseo-client-test-"));
// These are stand-ins. One says what it is told, and one ends at once.
const echo = path.join(import.meta.dirname, "../../parity/daemon-tests/stand-ins/acp-echo-fixture.cjs");
const providers = {
  // Nobody's account may be used.
  ...PROVIDERS_OFF,
  echo: {
    extends: "acp", label: "Echo", command: [process.execPath, echo, path.join(home, "echo-pids")],
    additionalModels: [{ id: "own/large", label: "Own large" }],
  },
  broken: { extends: "acp", label: "Broken", command: [process.execPath, "-e", "process.exit(1)"] },
};
await mkdir(path.join(home, ".paseo"));
await writeFile(path.join(home, ".paseo/config.json"), JSON.stringify({ version: 1, agents: { providers } }));
const daemon = await Daemon.start(sandboxed(originalDaemon()), {
  userHome: home, logFile: path.join(home, "daemon.log"), env: { PASEO_WEB_UI_ENABLED: "true" },
});
const { DaemonClient } = await import(pathToFileURL(parity.resolve("@getpaseo/client/internal/daemon-client")));
const client = new DaemonClient({ url: daemon.url, clientId: "measure", clientType: "cli" });
try {
  if (values.pictures) await mkdir(values.pictures, { recursive: true });
  await client.connect();
  for (const [name, file] of Object.entries(files)) {
    const folder = path.join(home, name);
    await mkdir(folder);
    const git = (...args) => execFileSync("git", ["-c", "user.name=a", "-c", "user.email=a@example.com", ...args], { cwd: folder });
    if (name === "shop") {
      git("init", "-q");
      git("commit", "-q", "--allow-empty", "-m", "Start");
    }
    if (file) await writeFile(path.join(folder, "paseo.json"), file);
    await client.openProject(folder);
  }
  const before = values.only ? JSON.parse(await readFile(file, "utf8")) : [];
  const measured = [];
  for (const look of looks) {
    const isWanted = !values.only || values.only.split(",").includes(look.name);
    const known = before.find(({ name }) => name === look.name);
    if (isWanted) measured.push(await measure(look));
    else if (known) measured.push(known);
  }
  await writeFile(file, `[\n  ${measured.map((look) => JSON.stringify(look)).join(",\n  ")}\n]\n`);
} finally {
  await browser.close();
  await client.close();
  await daemon.stop();
  await rm(home, { recursive: true, force: true });
}

async function measure({ name, size, page: route }) {
  const context = await browser.newContext({ viewport: size, deviceScaleFactor: 2, colorScheme: "dark" });
  const page = await context.newPage();
  await page.addInitScript(() => {
    localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: "2026-01-01T00:00:00Z" }));
  });
  // One of the pages of the host.
  const hostPage = route.split("/")[2];
  await page.goto(`http://${new URL(daemon.url).host}/settings${hostPage ? "/hosts" : route}`);
  if (route.startsWith("/hosts")) {
    const row = page.locator('[data-testid^="client-host-row-"]');
    await row.getByText("v0.").waitFor();
    // It says otherwise what this machine is and how it is called.
    await page.evaluate(() => {
      const key = "@paseo:daemon-registry";
      const hosts = JSON.parse(localStorage.getItem(key));
      for (const host of hosts) Object.assign(host, { label: "Parity", appearance: { ...host.appearance, icon: "server" } });
      localStorage.setItem(key, JSON.stringify(hosts));
    });
    await page.reload();
    await row.getByText("Parity").waitFor();
    if (name.startsWith("host-") || name === "host") {
      await row.click();
      await page.getByTestId("client-host-detail-page").waitFor();
    }
  }
  if (hostPage) {
    const id = await page.evaluate(() => JSON.parse(localStorage.getItem("@paseo:daemon-registry"))[0].serverId);
    await page.goto(`http://${new URL(daemon.url).host}/settings/hosts/${id}/${hostPage}`);
  }
  if (hostPage === "tools") {
    await page.getByTestId("host-agent-skills-card").waitFor();
    const [opens, opened] = {
      "tool-groups": [page.getByTestId("host-page-tools-row-toggle"), "host-page-tool-group-schedules"],
      prompt: [page.getByTestId("host-page-append-system-prompt-edit"), "host-page-append-system-prompt-save"],
      skills: [page.getByLabel("Choose skills"), "skill-selection-save"],
    }[name.replace("-phone", "")] ?? [];
    await page.waitForTimeout(500);
    await opens?.click();
    if (opened) await page.getByTestId(opened).waitFor();
  }
  if (hostPage === "terminals") {
    await page.getByTestId("terminal-profile-row-claude").waitFor();
    if (name.startsWith("profile")) {
      await page.getByTestId("terminal-profile-edit-claude").click();
      await page.getByTestId("terminal-profile-save-button").waitFor();
    }
  }
  if (hostPage === "providers") {
    const row = (id) => page.getByTestId(`provider-row-${id}`);
    await row("broken").getByTestId("settings-row-error-dot").waitFor({ timeout: 90_000 });
    await row("echo").getByText("model").waitFor({ timeout: 90_000 });
    if (!name.startsWith("providers")) {
      await row(name.startsWith("broken") ? "broken" : "echo").click();
      await page.getByTestId("provider-add-model").waitFor();
      if (name.startsWith("add-model")) {
        await page.getByTestId("provider-add-model").click();
        await page.getByTestId("add-custom-model-input").waitFor();
      }
    }
  }
  if (hostPage === "daemon") {
    const resumes = page.getByTestId("host-page-restart-recovery-switch");
    await resumes.waitFor();
    if (name.startsWith("resume")) {
      if ((await resumes.getAttribute("aria-checked")) !== "true") await resumes.click();
      await page.waitForTimeout(500);
      await page.getByTestId("host-page-restart-recovery-edit").click();
      await page.getByTestId("host-page-restart-recovery-save").waitFor();
    }
  }
  if (hostPage === "projects") {
    const wanted = { project: "shop", script: "shop", "blank-project": "blank", "broken-project": "broken" }[name.replace("-phone", "")];
    const row = (project) => page.locator(`[data-testid^="project-row-"][data-testid$="/${project}"]`);
    await row("shop").waitFor();
    if (wanted) {
      await row(wanted).click();
      await page.getByTestId(wanted === "broken" ? "invalid-callout" : "save-button").waitFor();
    }
    if (name.startsWith("script")) {
      await page.getByText("dev", { exact: true }).click();
      await page.getByTestId("script-edit-save").waitFor();
    }
  }
  const first = { general: "Language", appearance: "Theme", sidebar: "Sidebar view", chat: "Sending", notifications: "Enable notifications", about: "App version", shortcuts: "Toggle command center" };
  if (!route.startsWith("/hosts")) {
    const isAlonePage = size.width === PHONE.width && route !== "";
    const text = isAlonePage ? page.getByText(first[route.slice(1)]) : page.getByTestId("settings-section-general");
    await text.first().waitFor();
  }
  if (name.startsWith("shortcut-")) {
    const id = "paseo/settings.toggle";
    await page.getByTestId(`shortcut-actions-${id}`).click();
    await page.getByTestId(`shortcut-bind-${id}`).waitFor();
    if (name.startsWith("shortcut-recording")) {
      await page.getByTestId(`shortcut-bind-${id}`).click();
      await page.keyboard.press("Control+KeyK");
      await page.keyboard.press("Meta+KeyB");
    }
  }
  await page.mouse.move(size.width - 1, size.height - 1);
  await page.waitForTimeout(1500);
  if (values.pictures) await page.screenshot({ path: path.join(values.pictures, `${name}.png`) });
  const { places, texts } = await page.evaluate(() => {
    const isShown = (element) => element.checkVisibility({ visibilityProperty: true });
    const place = (own) => {
      const { x, y, width, height } = own.getBoundingClientRect();
      return [x, y, width, height];
    };
    const named = [...document.querySelectorAll("[data-testid]")].filter(isShown).map((own) => [own.dataset.testid, place(own)]);
    const isAlone = ([name]) => named.filter(([other]) => other === name).length === 1;
    const words = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const parent = node.parentElement;
      // The host is named after this machine.
      // So is where the daemon listens, and how fast it is, another time.
      if (/localhost:|^\.\.\.$|ms$/.test(node.data)) continue;
      if (!node.data.trim() || !isShown(parent) || parent.closest('[data-testid="settings-host-picker"]')) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      words.push([node.data, place(range)]);
    }
    return { places: Object.fromEntries(named.filter(isAlone)), texts: words };
  });
  await context.close();
  const own = Object.fromEntries(Object.entries(places).map(([name, place]) => [name.replace(home, ""), place]));
  return { name, size: [size.width, size.height], page: route.slice(1), places: own, texts };
}
