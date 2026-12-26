// Writes down what the original app lets the user choose for a new workspace in random stories, and
// what it asks the daemon for, for the tests of paseo-workspaces. That code is in no package, so this
// needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-new-workspaces.mjs <clone> [--stories 80] [--seed 1] > ../paseo-workspaces/tests/original-new-workspaces.jsonl
//
// With --several-hosts it writes down only which project is chosen while the user goes from one daemon to another:
//
//   node record-new-workspaces.mjs <clone> --several-hosts > ../paseo-workspaces/tests/original-new-workspace-projects.jsonl

import { createRequire, registerHooks } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" }, "several-hosts": { type: "boolean", default: false } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parityURL = new URL("../../parity/package.json", import.meta.url).href;
const parity = createRequire(parityURL);
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
const zod = pathToFileURL(protocol.resolve("zod")).href;
const script = (text) => `data:text/javascript,${encodeURIComponent(text)}`;

// Enough of React to run one hook again and again.
const react = {
  slots: [],
  at: 0,
  effects: [],
  hasChanged: false,
  slot(first) {
    const at = react.at++;
    if (!(at in react.slots)) react.slots[at] = first();
    return react.slots[at];
  },
  useState(first) {
    const slot = react.slot(() => ({ value: typeof first === "function" ? first() : first }));
    slot.set ??= (next) => {
      const value = typeof next === "function" ? next(slot.value) : next;
      react.hasChanged ||= !Object.is(value, slot.value);
      slot.value = value;
    };
    return [slot.value, slot.set];
  },
  isOld(slot, needs) {
    const same = slot.needs?.length === needs.length && needs.every((need, at) => Object.is(need, slot.needs[at]));
    slot.needs = needs;
    return same;
  },
  useMemo(make, needs) {
    const slot = react.slot(() => ({}));
    if (!react.isOld(slot, needs)) slot.value = make();
    return slot.value;
  },
  useCallback: (act, needs) => react.useMemo(() => act, needs),
  useEffect(act, needs) {
    if (!react.isOld(react.slot(() => ({})), needs)) react.effects.push(act);
  },
  run(hook) {
    for (;;) {
      react.at = 0;
      react.hasChanged = false;
      const result = hook();
      for (const act of react.effects.splice(0)) act();
      if (!react.hasChanged) return result;
    }
  },
};
globalThis.playedReact = react;
const STANDINS = {
  react: script("export const { useState, useMemo, useCallback, useEffect } = globalThis.playedReact; export const useSyncExternalStore = () => {};"),
  "@/contexts/session-workspace-upserts": script("export const isWorkspaceArchivePending = () => false;"),
  "@/stores/session-store-hooks": script("export const useWorkspaceStructure = () => {};"),
  "@/stores/session-store": script("export const normalizeWorkspaceDescriptor = (workspace) => workspace;"),
  "@/runtime/host-features": script("export const hostSupportsFeature = (info, feature) => info[feature];"),
  "@/data/query": script("export const useFetchQuery = () => {};"),
};
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@getpaseo/protocol/")) return next(name, { ...context, parentURL: parityURL });
    if (name === "zod") return { url: zod, shortCircuit: true };
    if (STANDINS[name]) return { url: STANDINS[name], shortCircuit: true };
    const from = name.startsWith("@/") ? path.join(app, name.slice(2)) : name.startsWith(".") && path.resolve(path.dirname(new URL(context.parentURL).pathname), name);
    const file = from && ["", ".ts", "/index.ts"].map((end) => from + end).find((file) => path.extname(file) && existsSync(file));
    return file ? { url: pathToFileURL(file).href, shortCircuit: true } : next(name, context);
  },
});
const load = (file) => import(pathToFileURL(path.join(app, file)).href);
const { buildWorkspaceStructure } = await load("projects/workspace-structure.ts");
const { hostProjectFromRoute, hostProjectFromWorkspace, resolveHostProjectCandidate, getWorktreeSupportForHostProject, getHostProjectId } = await load("projects/host-projects.ts");
const { useNewWorkspaceProjectPicker } = await load("screens/new-workspace/project-picker.ts");
const { createNewWorkspaceSetup, BranchInWorktreeError } = await load("screens/new-workspace/setup-model.ts");
const { useExistingWorktrees } = await load("screens/new-workspace/existing-worktrees.ts");
const picker = await load("screens/new-workspace-picker-item.ts");
const { createNewWorkspace } = await load("screens/new-workspace/create-workspace.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const some = (list, chance = 0.6) => list.filter(() => random() < chance);
const maybe = (name, value, chance = 0.6) => (random() < chance ? { [name]: value } : {});
const chance = (often) => random() < often;

const HOST = "srv";
const BRANCHES = ["main", "fix/one", "fix/two", "wip"];
const SHARED = ["remote:x", "remote:y", undefined];

// Of the projects of one story. None becomes a repository, or stops being one, while the page is open:
// what the original chooses then with a daemon before workspaces for folders is an accident.
let kinds = {};

const project = (id) => ({
  projectId: id,
  projectKey: pick(SHARED),
  projectDisplayName: pick(["Alpha", "beta", "Beta", "gamma 2", "gamma 10"]),
  ...maybe("projectCustomName", pick(["Own", null, ""]), 0.3),
  projectRootPath: `/repos/${id}`,
  projectKind: kinds[id],
});
const workspace = (project) => ({
  id: "w",
  projectId: project.projectId,
  projectRootPath: project.projectRootPath,
  projectKind: project.projectKind,
  projectDisplayName: project.projectDisplayName,
  project: { projectKey: project.projectKey },
});
const detail = (name) => ({
  name,
  committerDate: Math.floor(random() * 5),
  ...maybe("hasLocal", chance(0.7), 0.8),
  ...maybe("hasRemote", chance(0.7), 0.8),
  ...(chance(0.6) ? { localAhead: pick([0, 0, 1, 3]), localBehind: pick([0, 0, 1, 3]) } : {}),
});
const change = (number) => ({
  kind: "change_request",
  number,
  title: `Change ${number}`,
  url: `https://example.com/${number}`,
  state: "open",
  body: null,
  baseRefName: "main",
  headRefName: pick(["fix/one", " fix/two ", "", null]),
  labels: [],
  ...maybe("forge", pick(["github", "gitlab", "gitea"]), 0.7),
  ...maybe("projectPath", pick(["a/b", ""]), 0.3),
  ...maybe("updatedAt", pick(["1970-01-01T00:00:02.900Z", "1970-01-01T00:00:04Z", "never"]), 0.8),
});
const worktrees = () => {
  const free = some(BRANCHES, 0.5);
  const list = free.map((branchName, at) => ({
    path: `/home/me/trees/${at}`,
    branchName: chance(0.9) ? branchName : null,
    head: "abc",
    createdAt: pick(["2026-01-01T00:00:00Z", "2026-01-02T00:00:00Z", "never"]),
    containsCwd: false,
  }));
  if (list.length && chance(0.7)) list[0].containsCwd = true;
  return list;
};
const checkout = () => ({
  currentBranch: pick(["main", "wip", null]),
  upstreamRef: pick([undefined, null, "refs/remotes/origin/main", "refs/remotes/fork/wip"]),
  defaultBaseRef: pick([undefined, null, "refs/remotes/origin/main", "refs/heads/trunk"]),
});

/** What the screen puts together, which is in no file of its own. */
class Story {
  constructor(start) {
    Object.assign(this, start);
    react.slots = [];
    this.setup = createNewWorkspaceSetup(this.inputs({ kind: "unset" }), { persistIsolation: () => {}, syncBaseAttachment: () => {} });
    this.settle();
  }

  inputs(choice) {
    const project = choice.kind === "project" ? choice.project : null;
    const support = project && getWorktreeSupportForHostProject({ project, serverId: HOST });
    const placement = project ? { kind: "project", id: getHostProjectId(project, HOST), name: project.projectName } : { kind: choice.kind };
    return {
      serverId: HOST,
      locked: false,
      placement,
      canCreateWorktree: this.addsWorkspaces && Boolean(support) && support !== "unsupported",
      supportsMetadata: false,
      supportsRefActions: this.choosesAction,
      worktrees: project ? this.worktrees : [],
    };
  }

  settle() {
    const { projects } = buildWorkspaceStructure({ sessions: [{ serverId: HOST, projects: this.projects, workspaces: [] }] });
    const routeProject = this.route && hostProjectFromRoute({ serverId: HOST, ...this.route });
    const last = this.projects.find((project) => project.projectId === this.last);
    const input = {
      selectedServerId: HOST,
      projects,
      routeProject: (routeProject && projects.find((own) => getHostProjectId(own, HOST) === this.route.projectId)) ?? routeProject ?? null,
      routeProjectContextViewKey: routeProject?.viewKey ?? null,
      lastActiveProject: last ? hostProjectFromWorkspace({ serverId: HOST, workspace: workspace(last) }) : null,
      allowAllProjects: this.addsWorkspaces,
      noProject: { supported: this.hasNoProject, requested: this.wantsNoProject, projectsLoaded: this.isComplete, label: "No project" },
    };
    this.picker = react.run(() => useNewWorkspaceProjectPicker(input));
    this.now = this.inputs(this.picker.choice);
    this.setup.syncInputs(this.now);
  }

  bases() {
    const { selectedItem } = this.setup.getSnapshot().pickerSelection;
    const baseItem = selectedItem ?? picker.defaultBasePickerItem(this.checkout, this.isFork ? "fork" : "fresh");
    return { baseItem, ...picker.buildPickerOptionData({ branchDetails: this.branches, prItems: this.changes, baseItem }) };
  }

  /** As `useWorkspaceIsolation` does it. */
  place() {
    const { manualIsolation, existingWorktreePath } = this.setup.getSnapshot();
    const existing = react.run(() => (react.slots = [], useExistingWorktrees(this.now.worktrees)));
    const can = this.now.canCreateWorktree;
    if (can && existing.some((own) => own.path === existingWorktreePath)) return existingWorktreePath;
    return (manualIsolation ?? this.usual ?? "local") === "worktree" && can ? "worktree" : "local";
  }

  act(step) {
    const own = this.setup;
    if (step.told) Object.assign(this, step.told);
    if (step.project) {
      const before = this.picker.selectedProjectOptionId;
      this.picker.handleSelectProjectOption(step.project);
      if (before !== step.project) own.dispatchPicker({ type: "target-changed" });
    }
    if (step.isolation) own.chooseIsolation(step.isolation);
    if (step.existing) own.chooseExistingWorktree(step.existing);
    if (step.action) own.chooseRefAction(...step.action);
    if (step.base) own.chooseRef(this.bases().itemById.get(step.base));
    if (step.pasted) own.dispatchPicker({ type: "pr-detected" });
    if (step.found) own.dispatchPicker({ type: "pr-added", item: { kind: "github-pr", item: step.found } });
    this.settle();
  }

  async source() {
    const { choice } = this.picker;
    const place = this.place();
    let checkoutRequest;
    if (choice.kind === "project" && place === "worktree") {
      try {
        checkoutRequest = this.setup.checkoutRequestFor(this.bases().baseItem);
      } catch (error) {
        if (!(error instanceof BranchInWorktreeError)) throw error;
        return { held: { branch: error.branchName, path: error.worktree.path, isProject: error.worktree.containsCwd } };
      }
    }
    if (choice.kind === "unset") return null;
    let asked;
    const createWorkspace = ({ source }) => ((asked = source), { workspace: {} });
    const sourceDirectory = place === "local" || place === "worktree" ? this.picker.selectedSourceDirectory : place;
    await createNewWorkspace({
      placement: choice.kind === "project" ? { ...choice, isolation: place === "worktree" ? "worktree" : "local", sourceDirectory, worktreeSlug: "slug", checkoutRequest, branchName: null } : choice,
      idempotencyKey: "",
      launchTarget: { kind: "chat" },
      resolveClient: () => ({ createWorkspace, getLastServerInfoMessage: () => ({ projectlessWorkspaces: true }) }),
      metadata: {},
      prompt: "",
      attachments: [],
      mergeWorkspaces: () => {},
      serverId: HOST,
      messages: {},
    });
    return asked;
  }

  async see() {
    const { options, itemById, selectedOptionId } = this.bases();
    const list = (kind, action) => picker.refListOptions({ options, itemById, selectedOptionId, kind, action }).map(({ id, label }) => [id, label]);
    const slots = react.slots;
    const existing = react.run(() => (react.slots = [], useExistingWorktrees(this.now.worktrees)));
    const place = this.place();
    const source = await this.source();
    react.slots = slots;
    const spoken = [...itemById.values()].filter((item) => item.kind === "branch").map((item) => [item.accessibilityLabel, item.divergenceLabel ?? null]);
    const chosen = itemById.get(selectedOptionId);
    return {
      choice: this.picker.selectedProjectOptionId,
      projects: this.picker.projectPickerOptions.map(({ label }) => label),
      existing: existing.map(({ path, name }) => [path, name]),
      place,
      bases: { chosen: chosen ? picker.pickerItemLabel(chosen) : null, off: list("branch", "branch-off"), work: list("branch", "checkout"), changes: list("github-pr", "checkout"), spoken: spoken.sort() },
      source,
    };
  }
}

function step(story) {
  const { options, itemById } = story.bases();
  const steps = [
    () => ({ told: { projects: some(["p1", "p2", "p3"], 0.7).map(project), isComplete: true } }),
    () => ({ told: { worktrees: worktrees() } }),
    () => ({ told: { branches: some(BRANCHES).map(detail), changes: some([1, 2, 3]).map(change), checkout: checkout() } }),
    () => story.picker.projectPickerOptions.length > 0 && { project: pick(story.picker.projectPickerOptions).id },
    () => ({ isolation: pick(["local", "worktree", "worktree"]) }),
    () => story.worktrees.length > 0 && { existing: pick(story.worktrees).path },
    () => ({ action: [pick(["branch", "branch", "github-pr"]), pick(["branch-off", "checkout", "checkout"])] }),
    () => options.length > 0 && { base: pick(options.filter(({ id }) => itemById.has(id))).id },
    () => ({ pasted: true }),
    () => ({ found: change(pick([4, 5])) }),
  ];
  return pick(steps)() || { isolation: "worktree" };
}

/** The choice of the project alone, with several daemons. */
class Travel {
  constructor(start) {
    Object.assign(this, start);
    react.slots = [];
    this.settle();
  }

  settle() {
    const { projects } = buildWorkspaceStructure({ sessions: this.hosts.map(({ id, projects }) => ({ serverId: id, projects, workspaces: [] })) });
    const from = this.route && hostProjectFromRoute({ serverId: this.route.host, ...this.route });
    const last = this.last && this.hosts.find(({ id }) => id === this.last.host).projects.find((own) => own.projectId === this.last.id);
    const input = {
      selectedServerId: this.host,
      projects,
      routeProject: from && (resolveHostProjectCandidate({ candidate: from, projects, serverId: this.route.host }) ?? from),
      routeProjectContextViewKey: from?.viewKey ?? null,
      lastActiveProject: last ? hostProjectFromWorkspace({ serverId: this.last.host, workspace: workspace(last) }) : null,
      allowAllProjects: this.hosts.find(({ id }) => id === this.host).addsWorkspaces,
      noProject: { supported: true, requested: false, projectsLoaded: true, label: "No project" },
    };
    this.picker = react.run(() => useNewWorkspaceProjectPicker(input));
  }

  sees() {
    const { selectedProjectOptionId, selectedProject, selectedSourceDirectory, projectPickerOptions } = this.picker;
    const id = selectedProject && getHostProjectId(selectedProject, this.host);
    return { choice: selectedProjectOptionId, id, folder: selectedSourceDirectory, projects: projectPickerOptions.map(({ id, label }) => [id, label]) };
  }

  act(step) {
    if (step.hosts) this.hosts = step.hosts;
    if (step.host) this.host = step.host;
    if (step.project) this.picker.handleSelectProjectOption(step.project);
    this.settle();
    return this.sees();
  }
}

function travel() {
  const ids = ["one", "two", "three"];
  // Each daemon has its own projects behind the same ids.
  const kindsOf = Object.fromEntries(ids.map((id) => [id, Object.fromEntries(["p1", "p2", "p3"].map((own) => [own, pick(["git", "git", "directory"])]))]));
  const adds = Object.fromEntries(ids.map((id) => [id, chance(0.85)]));
  const host = (id) => {
    kinds = kindsOf[id];
    const projects = some(["p1", "p2", "p3"], 0.7).map((own) => ({ ...project(own), projectRootPath: `/${id}/${own}` }));
    return { id, addsWorkspaces: adds[id], projects };
  };
  const start = {
    hosts: ids.map(host),
    host: pick(ids),
    last: chance(0.6) ? { host: pick(ids), id: pick(["p1", "p2", "p3"]) } : null,
    route: chance(0.4) ? { host: pick(ids), projectId: pick(["p1", "p2", "p9"]), sourceDirectory: "/new", displayName: "New" } : null,
  };
  const story = new Travel(start);
  const steps = [{ sees: story.sees() }];
  for (let count = 0; count < 8; count++) {
    const options = story.picker.projectPickerOptions;
    const at = pick(ids);
    const step = pick([
      () => ({ host: at }),
      () => ({ host: at }),
      () => ({ project: pick(options).id }),
      () => ({ hosts: story.hosts.map((own) => (own.id === at ? host(at) : own)) }),
    ])();
    steps.push({ ...step, sees: story.act(step) });
  }
  return { start, steps };
}

if (values["several-hosts"]) {
  for (let at = 0; at < Number(values.stories); at++) console.log(JSON.stringify(travel()));
  process.exit();
}

for (let at = 0; at < Number(values.stories); at++) {
  kinds = Object.fromEntries(["p1", "p2", "p3"].map((id) => [id, pick(["git", "git", "directory"])]));
  const first = some(["p1", "p2", "p3"], 0.6).map(project);
  const start = {
    projects: chance(0.8) ? first : [],
    isComplete: chance(0.7),
    addsWorkspaces: chance(0.85),
    hasNoProject: chance(0.7),
    choosesAction: chance(0.8),
    wantsNoProject: chance(0.15),
    route: chance(0.3) ? { projectId: pick(["p1", "p9"]), sourceDirectory: "/repos/new", displayName: pick(["New", " "]) } : null,
    last: pick(["p1", "p2", "p3", null]),
    usual: pick([null, "local", "worktree", "worktree"]),
    isFork: chance(0.2),
    worktrees: worktrees(),
    branches: BRANCHES.map(detail),
    changes: [1, 2].map(change),
    checkout: checkout(),
  };
  const story = new Story(structuredClone(start));
  const steps = [{ sees: await story.see() }];
  for (let count = 0; count < 8; count++) {
    const next = structuredClone(step(story));
    story.act(structuredClone(next));
    steps.push({ ...next, sees: await story.see() });
  }
  console.log(JSON.stringify({ start, steps }));
}
