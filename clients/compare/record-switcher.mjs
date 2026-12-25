// Switches between random workspaces with the parts of the original app that do it, and writes down what one can switch
// to and what opens. The Rust client has to do the same: see paseo-workspaces/tests/switched.rs.
//
//   node record-switcher.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { clock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { isWorkspaceCandidateStillLive, readWorkspaceSwitcherCandidates } from "@/workspace-switcher/internal/snapshot";
  export { createWorkspaceSwitcherSession } from "@/workspace-switcher/internal/session";
  export { createWorkspaceMruStore } from "@/workspace-switcher/internal/mru-store";
  export { normalizeProjectDescriptor, normalizeWorkspaceDescriptor, useSessionStore } from "@/stores/session-store";
`, {
  "@/runtime/host-runtime": `export const getHostRuntimeStore = () => ({
    getHosts: () => globalThis.playedHosts, getSnapshot: () => ({ connectionStatus: "online" }),
  });`,
});

const NAMES = ["api", "API", "Api 2", "api 10", "api-2", "fix (a)", "fix: b", "zoo", "a b", "ab", ""];
const STATES = ["needs_input", "failed", "running", "attention", "done"];
const START = Date.UTC(2026, 0, 1);

async function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const time = () => new Date(START + Math.floor(random() * 6) * 60_000).toISOString();
  const count = (most) => Math.floor(random() * (most + 1));
  const isSmall = random() < 0.3;

  const hosts = Array.from({ length: pick([1, 1, 2, 3]) }, (_, index) => {
    const projects = Array.from({ length: count(3) }, (_, index) => ({
      projectId: `p${index}`, projectKey: maybe(`remote:github.com/team/${pick(["one", "two"])}`, 0.6), projectDisplayName: pick(NAMES),
      projectCustomName: pick([undefined, null, null, pick(NAMES)]), projectRootPath: `/work/p${index}`, projectKind: "git",
    }));
    const places = [...projects.map(({ projectId }) => projectId), null, "unknown"];
    const workspaces = Array.from({ length: count(isSmall ? 2 : 6) }, (_, index) => ({
      id: `w${index}`, projectId: pick(places), projectDisplayName: null, projectRootPath: null, workspaceDirectory: `/work/w${index}`,
      projectKind: null, workspaceKind: "worktree", name: pick(NAMES), title: pick([undefined, null, null, "", pick(NAMES)]),
      activityAt: null, background: maybe(true, 0.1), archivingAt: maybe(time(), 0.1) ?? null, status: pick(STATES),
      statusEnteredAt: maybe(maybe(time()) ?? null), lastUserMessageAt: maybe(maybe(time()) ?? null), createdAt: maybe(time(), 0.8),
    }));
    return { id: `host-${index}`, projects, workspaces };
  });
  const before = structuredClone(hosts);
  const tell = () => {
    globalThis.playedHosts = hosts.map(({ id }) => ({ serverId: id, label: id }));
    app.useSessionStore.setState({
      sessions: Object.fromEntries(hosts.map((host) => [host.id, {
        projects: new Map(host.projects.map((one) => [one.projectId, app.normalizeProjectDescriptor(one)])),
        workspaces: new Map(host.workspaces.map((one) => [one.id, app.normalizeWorkspaceDescriptor(one)])),
      }])),
    });
  };
  tell();
  const all = hosts.flatMap(({ id, workspaces }) => workspaces.map((one) => ({ serverId: id, workspaceId: one.id })));
  const some = () => (random() < 0.9 && all.length > 0 ? pick(all) : { serverId: pick(["host-0", " ", "gone"]), workspaceId: pick(["w0", "", "gone"]) });
  const spaced = ({ serverId, workspaceId }) => ({ serverId: ` ${serverId}\n`, workspaceId });

  const keep = () => {
    const list = Array.from({ length: pick([0, 3, 8, 60]) }, (_, index) => (index < 8 ? some() : { serverId: "old", workspaceId: `${index}` }));
    if (random() < 0.7) return JSON.stringify(list.filter(({ serverId, workspaceId }) => serverId.trim() && workspaceId.trim()));
    return pick(["", "[", "{}", "null", JSON.stringify([...list, 7]), JSON.stringify(list.map((one) => ({ ...one, more: 1 }))), JSON.stringify(list.map(spaced))]);
  };
  const kept = maybe(keep(), 0.7) ?? null;
  let stored = kept;
  const recent = app.createWorkspaceMruStore({
    read: async () => stored, write: async (value) => void (stored = value), clear: async () => void (stored = null),
  });
  await recent.hydrate();
  const keyOf = ({ serverId, workspaceId }) => `${serverId}:${workspaceId}`;
  const begun = { recent: recent.getOrder().map(keyOf), stored };

  let opened = null;
  const switcher = app.createWorkspaceSwitcherSession({
    onCommit: (target) => void (opened = { key: keyOf(target), isThere: app.isWorkspaceCandidateStillLive(target) }),
    scheduler: { setTimeout: clock.set, clearTimeout: clock.clear },
  });
  let current = maybe(some(), 0.8) ?? null;
  const getItems = () => app.readWorkspaceSwitcherCandidates({ mru: recent.getOrder(), currentWorkspace: current });
  const steps = [];
  let last = {};
  for (let index = 0; index < 40; index += 1) {
    const does = pick([
      "cycle", "cycle", "cycle", "cycle", "wait", "wait", "letGo", "letGo", "letGo", "step", "visit", "visit", "visit", "chooseSelected", "choose",
      "cancel", "show", "tell",
    ]);
    const step = { does };
    opened = null;
    if (does === "cycle") {
      Object.assign(step, { delta: pick([1, 1, -1]), isHeld: random() < 0.8, current: current && keyOf(current) });
      step.result = switcher.triggerCycle({ delta: step.delta, releaseModifier: step.isHeld ? "Control" : null, currentWorkspace: current, getItems });
    } else if (does === "show") {
      step.current = current && keyOf(current);
      switcher.openSticky({ currentWorkspace: current, getItems });
    } else if (does === "wait") {
      step.time = pick([50, 109, 110, 200]);
      await clock.advance(step.time);
    } else if (does === "letGo") {
      switcher.handleKeyUp({ key: "Control", code: "ControlLeft", ctrlKey: false, altKey: false, metaKey: false, shiftKey: false });
    } else if (does === "step") {
      step.delta = pick([1, -1]);
      switcher.step(step.delta);
    } else if (does === "chooseSelected") {
      switcher.commitSelected();
    } else if (does === "choose") {
      step.place = count(5);
      switcher.commitIndex(step.place);
    } else if (does === "cancel") {
      pick([switcher.cancel, switcher.handleBlur])();
    } else if (does === "visit") {
      current = some();
      const visited = random() < 0.2 ? spaced(current) : current;
      Object.assign(step, { visited });
      recent.recordVisit(visited);
    } else {
      // A workspace goes or changes while the list may be open.
      const { workspaces } = pick(hosts);
      const place = count(5);
      step.host = hosts.findIndex((host) => host.workspaces === workspaces);
      if (workspaces[place]) {
        const change = pick([{ background: true }, { archivingAt: time() }, { statusEnteredAt: time() }, null]);
        if (change) Object.assign(workspaces[place], change);
        else workspaces.splice(place, 1);
      }
      step.workspaces = structuredClone(workspaces);
      tell();
    }
    await settle();
    const now = switcher.getSnapshot();
    const after = {
      phase: now.phase, isHeld: now.mode === "hold", selected: now.selectedIndex, recent: recent.getOrder().map(keyOf), stored,
      items: now.items.map((item) => ({
        key: item.workspaceKey, title: item.title, project: item.project?.name ?? null, used: item.activityAt?.getTime() ?? null,
      })),
    };
    // Only what is new.
    step.after = Object.fromEntries(Object.entries(after).filter(([name, value]) => JSON.stringify(value) !== JSON.stringify(last[name])));
    last = after;
    if (opened) step.opened = opened;
    steps.push(step);
  }
  switcher.cancel();
  return { seed, hosts: before, kept, begun, steps };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) stories.push(await story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories, ${stories.flatMap(({ steps }) => steps).filter(({ opened }) => opened).length} times opened`);
