// Lets made-up daemons tell the original app something, and writes down what it shows through a made-up system, what a
// click opens, and what stands on the icons. No notification comes onto a screen. The Rust client has to do the same:
// see paseo-notifications/tests/original.rs.
//
//   node record-notifications.mjs <Paseo's source, at the version of the port> <file> [--stories 200] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "200" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;

/** What Electron and the browser have, as far as the original uses it here. */
const system = { calls: {}, settings: "", shown: [], hasWindow: true };
globalThis.madeUpSystem = system;

class Shown {
  constructor(notice) {
    Object.assign(this, { notice, listeners: {} });
  }

  on(event, listener) {
    this.listeners[event] = listener;
  }

  addEventListener(event, listener) {
    this.on(event, listener);
  }

  click() {
    this.listeners.click();
  }

  static isSupported = () => system.permission === "granted";
}
system.Notification = class extends Shown {
  show() {
    system.shown.push(this);
  }
};
system.toWindow = { send: (_, payload) => system.onClick(payload) };
const appWindow = {
  isDestroyed: () => false, isMinimized: () => false, show() {}, focus: () => (system.focused += 1), webContents: system.toWindow,
};
system.windows = () => (system.hasWindow ? [appWindow] : []);
class InBrowser extends Shown {
  constructor(title, { body }) {
    super({ title, body });
    system.shown.push(this);
  }

  static get permission() {
    return system.permission;
  }

  static requestPermission() {
    system.asked += 1;
    return new Promise((resolve) => (system.answer = resolve));
  }
}

const page = new EventTarget();
for (const name of ["addEventListener", "removeEventListener", "dispatchEvent"]) globalThis[name] = page[name].bind(page);
globalThis.window = globalThis;
globalThis.__dirname = "nowhere";
globalThis.focus = () => (system.focused += 1);

const app = await buildApp(source, `
  export {
    deliverAgentAttentionOsNotification, deliverPluginOsNotification, deliverTerminalAttentionOsNotification,
  } from "@/contexts/session-notifications";
  export { sendOsNotification, ensureOsNotificationPermission } from "@/utils/os-notifications";
  export { createNotificationOpenRouter } from "@/notification-open/model";
  export { createNotificationOpenSource } from "@/notification-open/source.electron";
  export { selectMacDockBadgeCount } from "@/utils/desktop-badge-state";
  export { deriveFaviconStatus } from "@/utils/favicon-status";
  export { normalizeNotificationPreferences } from "@getpaseo/protocol/notification-preferences";
  export { registerNotificationHandlers } from "../../desktop/src/features/notifications";
  export { getDesktopSettingsStore } from "../../desktop/src/settings/desktop-settings-electron";
`, {
  "react-native": partly(`Platform: { OS: "web", select: ({ web }) => web }, AppState: { currentState: "active" }`),
  "node:fs/promises": partly(
    `readFile: async () => system.settings, writeFile: async (_, text) => { system.settings = text; }, mkdir: async () => {}, rename: async () => {}`,
    "const system = globalThis.madeUpSystem;",
  ),
  "node:crypto": "export const randomUUID = () => 'made-up';",
  electron: partly(
    `app: { getPath: () => "nowhere", name: "Paseo" }, Notification: system.Notification,
    ipcMain: { handle: (name, act) => { system.calls[name] = act; } },
    nativeImage: { createFromPath: () => ({ isEmpty: () => true }) },
    BrowserWindow: { fromWebContents: () => system.windows()[0] ?? null, getAllWindows: () => system.windows() }`,
    "const system = globalThis.madeUpSystem;",
  ),
});
app.registerNotificationHandlers();
const desktop = {
  notification: {
    isSupported: () => system.calls["paseo:notification:isSupported"](),
    sendNotification: (payload) => system.calls["paseo:notification:send"]({ sender: system.toWindow }, payload),
  },
  events: { on: (_, listener) => { system.onClick = listener; return () => {}; } },
};

const send = (payload) => app.sendOsNotification(payload).catch((error) => {
  console.error(error);
  process.exit(1);
});
const soon = async () => {
  for (let turn = 0; turn < 3; turn += 1) await settle();
};
const EVENTS = ["agentPermission", "agentError", "agentFinished", "terminalNeedsInput", "terminalFinished"];
const STATES = ["needs_input", "failed", "running", "waiting", "attention", "done"];

async function story(seed) {
  const random = randomFrom(seed);
  const chance = (often) => random() < often;
  const pick = (list) => list[Math.floor(random() * list.length)];
  const some = (most, make) => Array.from({ length: Math.floor(random() * (most + 1)) }, make);
  const id = (name) => (chance(0.06) ? pick(["", "  ", ` ${name}\ufeff`, `\u0085${name}`]) : name);
  const text = () => pick(["Agent finished", "All done", "Agent needs permission", "Run `ls`", " Run `ls`? ", "\ufeff zsh \n", "", "  ", "\u0085"]);
  const onDesktop = chance(0.5);
  Object.assign(system, {
    settings: `{"migrations":{"daemonStopOnQuitDefaultApplied":true}}`, shown: [], hasWindow: true, focused: 0, asked: 0, answer: null, onClick: null,
    permission: onDesktop ? pick(["granted", "granted", "granted", "denied"]) : pick(["granted", "default", "default", "denied"]),
  });
  globalThis.window.paseoDesktop = onDesktop ? desktop : undefined;
  globalThis.Notification = InBrowser;

  const opened = [];
  const waiters = [];
  let isReady = false;
  const open = (target) => opened.push(target);
  const router = app.createNotificationOpenRouter({
    source: app.createNotificationOpenSource(),
    openAgent: (target) => open({ kind: "agent", ...target }),
    openTerminal: open,
    openPlugin: open,
    openRoute: (route) => open({ kind: "host", serverId: decodeURIComponent(route.match(/^\/h\/([^/]+)/)[1]) }),
    whenReadyToNavigate: () => (isReady ? Promise.resolve() : new Promise((resolve) => waiters.push(resolve))),
  });
  const stop = router.start();

  let raw = { events: {}, plugins: {} };
  const wish = () => {
    const [part, name] = pick([["", "enabled"], ["plugins", "enabled"], ["muted", pick(["p", "q"])], ...EVENTS.map((name) => ["events", name])]);
    const isOn = chance(part === "events" ? 0.8 : 0.75);
    if (part === "muted") raw = { ...raw, plugins: { ...raw.plugins, muted: isOn ? [] : [name] } };
    else if (part) raw = { ...raw, [part]: { ...raw[part], [name]: isOn } };
    else raw = { ...raw, [name]: isOn };
    return { do: "wish", part, name, isOn };
  };
  const told = { h: new Map(), g: new Map() };
  const deliver = (act) => (input) => act({
    preferences: app.normalizeNotificationPreferences(raw), sendNotification: send, ...input,
  });
  let minute = 10;
  const steps = {
    agent() {
      const [host, agentId, reason] = [pick(["h", "g"]), pick(["a", "b"]), pick(["finished", "error", "permission"])];
      minute += pick([-1, 0, 1, 1, 2]);
      const payload = {
        agentId, reason, shouldNotify: chance(0.9),
        timestamp: chance(0.05) ? "never" : `2026-12-25T10:${String(Math.max(0, minute)).padStart(2, "0")}:00.000Z`,
        notification: {
          title: text(), body: text(),
          data: { serverId: id(host), ...(chance(0.95) ? { workspaceId: pick(["w", "w", "w", "w", "w", "", " "]) } : {}), agentId: id(agentId), reason },
        },
      };
      const sight = chance(0.4) ? null : { agent: chance(0.3) ? null : pick(["a", "b"]) };
      // As in session-context.tsx.
      if (payload.shouldNotify) {
        deliver(app.deliverAgentAttentionOsNotification)({
          serverId: host, params: payload, isActivelyVisible: sight !== null, attentionNotified: told[host],
          session: { focusedAgentId: sight?.agent ?? null, agentStreamHead: new Map(), agentStreamTail: new Map(), agents: new Map(), pendingPermissions: new Map() },
        });
      }
      return { do: "agent", host, payload, sight };
    },
    terminal() {
      const host = pick(["h", "g"]);
      const payload = {
        ...(chance(0.5) ? { serverId: id(pick(["h", "g"])) } : {}), terminalId: id("t"), cwd: "/repo", ...(chance(0.7) ? { workspaceId: id("w") } : {}),
        reason: pick(["finished", "needs_input"]), title: text(), body: text(), shouldNotify: chance(0.9),
      };
      deliver(app.deliverTerminalAttentionOsNotification)({ serverId: host, payload });
      return { do: "terminal", host, payload };
    },
    plugin() {
      const host = pick(["h", "g"]);
      const params = () => pick([{}, { tab: "one", " ": "no" }, { tab: "one", next: "" }]);
      const targets = [
        { type: "agent", agentId: id("a") }, { type: "workspace", workspaceId: id("w") },
        { type: "screen", screenId: id("s"), ...(chance(0.8) ? { params: params() } : {}) }, { type: "other" },
      ];
      const payload = {
        ...(chance(0.5) ? { serverId: id(pick(["h", "g"])) } : {}), pluginId: pick(["p", "q", "p", "q", id("p")]), notificationId: id("n"), title: text(), body: text(),
        ...(chance(0.7) ? { open: pick(targets) } : {}), ...(chance(0.5) ? { data: pick([{}, { count: 2, of: ["x"] }]) } : {}), shouldNotify: chance(0.9),
      };
      deliver(app.deliverPluginOsNotification)({ serverId: host, payload });
      return { do: "plugin", host, payload };
    },
    wish,
    try() {
      // As in use-desktop-permissions.ts.
      void send({ title: "Paseo notification test", body: "If you can see this, desktop notifications work." });
      return { do: "try" };
    },
    answer() {
      if (!system.answer) return null;
      const permission = pick(["granted", "granted", "denied", "default"]);
      system.permission = permission;
      system.answer(permission);
      system.answer = null;
      return { do: "answer", permission };
    },
    click() {
      if (system.shown.length === 0) return null;
      const index = Math.floor(random() * system.shown.length);
      system.hasWindow = !onDesktop || chance(0.9);
      system.shown[index].click();
      return { do: "click", index, hasWindow: system.hasWindow };
    },
    ready() {
      isReady = !isReady;
      if (isReady) for (const resolve of waiters.splice(0)) resolve();
      return { do: "ready", isReady };
    },
    sound() {
      if (!onDesktop) return null;
      const playSound = chance(0.5);
      void app.getDesktopSettingsStore().patch({ notifications: { playSound } });
      return { do: "sound", playSound };
    },
  };
  const start = system.permission;
  const lines = [];
  let seen = 0;
  const kinds = ["agent", "agent", "agent", "terminal", "plugin", "click", "click", "click", "wish", "answer", "ready", "sound", "try"];
  const play = async (step) => {
    if (!step) return;
    await soon();
    const shown = system.shown.slice(seen).map(({ notice: { title, body, silent } }) => [title, body ?? null, silent ?? false]);
    seen = system.shown.length;
    const news = { ...(shown.length > 0 && { shown }), ...(opened.length > 0 && { opened: opened.splice(0) }) };
    lines.push({ ...step, ...news, asked: system.asked, focused: system.focused });
  };
  if (onDesktop) await play(steps.sound());
  for (let turn = 0; turn < 24; turn += 1) await play(steps[pick(kinds)]());
  if (system.answer) await play(steps.answer());
  stop();

  const showBackground = chance(0.5);
  const hosts = some(3, () => ({
    workspaces: some(4, () => ({ status: pick(STATES), background: chance(0.3) })),
    agents: some(3, () => ({
      status: pick(["idle", "idle", "idle", "running", "error"]), background: chance(0.2), isArchived: chance(0.2), requiresAttention: chance(0.3),
      asks: chance(0.2), workspace: chance(0.2) ? null : Math.floor(random() * 4),
    })),
  }));
  const sessions = Object.fromEntries(hosts.map(({ workspaces, agents }, host) => [host, {
    workspaces: new Map(workspaces.map((workspace, index) => [String(index), workspace])),
    agents: new Map(agents.map(({ isArchived, asks, workspace, ...agent }, index) => [index, {
      ...agent, archivedAt: isArchived ? new Date(0) : null, pendingPermissions: asks ? [{}] : [], workspaceId: workspace === null ? undefined : String(workspace),
    }])),
  }]));
  const signs = {
    hosts, showBackground, number: app.selectMacDockBadgeCount({ sessions }, { showBackground }) ?? null, tab: app.deriveFaviconStatus({ sessions }, { showBackground }),
  };
  return { onDesktop, permission: start, steps: lines, signs };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) stories.push(await story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const steps = stories.flatMap(({ steps }) => steps);
const kinds = steps.flatMap(({ opened }) => opened ?? []).reduce((all, { kind }) => ({ ...all, [kind]: (all[kind] ?? 0) + 1 }), {});
console.log(`${stories.length} stories, ${steps.flatMap(({ shown }) => shown ?? []).length} notices, opened: ${JSON.stringify(kinds)}`);
