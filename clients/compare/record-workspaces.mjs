// Gives random projects, workspaces and agents to the parts of the original app that make the list in the sidebar, and
// writes down what is in it. The Rust client has to say the same: see paseo-workspaces/tests/listed.rs.
//
//   node record-workspaces.mjs <Paseo's source, at the version of the port> <file> [--lists 200] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { lists: { type: "string", default: "200" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { buildSidebarProjection } from "@/components/sidebar/workspaces/internal/projection";
  export { resolveSidebarGroupVisibility } from "@/components/sidebar/sidebar-group-visibility";
  export { resolveProjectSort } from "@/components/sidebar/sidebar-sort";
  export { filterWorkspacesByLabels, resolveActiveLabelFilter } from "@/components/sidebar/sidebar-labels";
  export { filterWorkspacesByProjects, resolveActiveProjectFilters } from "@/components/sidebar/sidebar-project-filter";
  export { offeredSidebarSorts, resolveSidebarSort, sortNeedsHostSortTimes } from "@/components/sidebar/sidebar-sort";
  export { selectMetaRowItems } from "@/components/sidebar/workspace-meta-row/meta-items";
  export { resolveSidebarWorkspacePrimaryLabel } from "@/components/sidebar/sidebar-workspace-title";
  export { normalizeWorkspaceLabelName, workspaceLabelKey } from "@getpaseo/protocol/workspace-labels";
  export { getRelativeSidebarShortcutTarget } from "@/utils/sidebar-shortcuts";
  export { selectCheckSummary } from "@/components/sidebar/workspace-meta-row/check-summary";
  export { selectWorkspaceServiceSummary } from "@/components/sidebar/workspace-meta-row/service-summary";
  export {
    applyStoredOrdering, buildSidebarWorkspaceEntries, computeSidebarOrderUpdates, createSidebarWorkspacePlacementSelector,
  } from "@/hooks/sidebar-workspaces-view-model";
  export { buildWorkspaceStructure } from "@/projects/workspace-structure";
  export { composeWorkspaceStructure } from "@/stores/session-store-hooks/selectors";
  export { normalizeProjectDescriptor, normalizeWorkspaceDescriptor } from "@/stores/session-store";
  export { normalizeAgentSnapshot } from "@/utils/agent-snapshots";
  export { buildWorkspaceAgentActivityIndex } from "@/utils/workspace-agent-activity";
  export { en } from "@/i18n/resources/en";
`);
const t = (key, all = {}) => key.split(".").reduce((found, part) => found[part], app.en)
  .replace(/{{(\w+)}}/g, (_, name) => all[name]);

const service = (scripts) => {
  const own = app.selectWorkspaceServiceSummary(scripts);
  return own && [own.name, own.health !== "unhealthy"];
};
const checks = (hint) => {
  const own = app.selectCheckSummary(hint);
  return own?.state === "running" ? [own.completed, own.total] : own?.state ?? null;
};

const STATES = ["needs_input", "failed", "running", "waiting", "attention", "done"];
const NAMES = ["api", "API", "Api 2", "api 10", "api-2", "api_2", "fix (a)", "fix: b", "zoo", "Über", "#12", "a.b", "a b", "ab", "1", "01", ""];
/** Several ways to write some of them. The last two are no labels. */
const LABELS = ["Urgent", " urgent", "Later", "needs  review", "Needs Review", "gone", "", "  "];
const ROW_ITEMS = ["branch", "project", "host", "changeRequest", "services", "labels", "waitingCount", "heartbeats"];
const URLS = [
  "https://github.com/a/b/pull/12", "https://git.example.com/a/b/-/merge_requests/7/diffs", "https://example.com/a/b/pulls/3?x=/pull/9",
  "https://example.com/a/pull/x/pull/4#top", "https://example.com/pull", "https://example.com/issues/5",
];
const START = Date.UTC(2026, 0, 1);

function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const some = (list, chance) => list.filter(() => random() < chance);
  const time = () => new Date(START + Math.floor(random() * 12) * 60_000).toISOString();
  const count = (most) => Math.floor(random() ** 2 * (most + 1));
  const name = () => pick(NAMES.filter((name) => name !== "Über"));

  const hosts = Array.from({ length: pick([1, 1, 2, 3]) }, (_, index) => {
    const id = `host-${index}`;
    const projects = Array.from({ length: count(5) }, (_, index) => {
      const repository = maybe(`remote:github.com/team/${pick(["one", "two", "three"])}`, 0.6);
      return {
        projectId: pick([`/work/p${index}`, `prj_${index}`]), projectKey: repository, projectDisplayName: name(),
        projectCustomName: pick([undefined, null, null, name()]), projectRootPath: `/work/p${index}`,
        projectKind: pick(["git", "directory", "non_git"]),
      };
    });
    const places = [...projects.map(({ projectId }) => projectId), null, "unknown"];
    const isBusy = random() < 0.3;
    const inBackground = pick([0.1, 0.1, 1]);
    const workspaces = Array.from({ length: count(isBusy ? 50 : 12) }, (_, index) => {
      const projectId = pick(isBusy ? places.slice(0, 2) : places);
      const project = projects.find((project) => project.projectId === projectId);
      return {
        id: `w${index}`, projectId, projectDisplayName: project?.projectDisplayName ?? maybe("other") ?? null,
        projectCustomName: project?.projectCustomName ?? null, projectRootPath: project?.projectRootPath ?? null,
        workspaceDirectory: `/work/w${index}`, projectKind: project?.projectKind ?? null, workspaceKind: "worktree", name: name(),
        background: maybe(true, inBackground), status: random() < 0.6 ? "done" : pick(STATES), statusEnteredAt: maybe(maybe(time()) ?? null),
        createdAt: maybe(time(), 0.8), lastUserMessageAt: maybe(maybe(time()) ?? null), pinnedAt: maybe(time(), pick([0, 0.1, 0.8])) ?? null,
        archivingAt: null, activityAt: null, branch: pick([undefined, null, "main", " x ", "HEAD", ""]),
        labels: maybe(some(LABELS, 0.25), 0.6), waitingOn: maybe(count(3)), heartbeatCount: maybe(count(3)),
        gitRuntime: maybe({ currentBranch: pick([null, "own", "HEAD"]) }),
        githubRuntime: maybe({ pullRequest: maybe({
          url: pick(URLS), title: "", state: pick(["open", "closed", "merged", "OPEN"]), baseRefName: "main", headRefName: "x",
          isMerged: random() < 0.2,
          checks: maybe(Array.from({ length: count(5) }, (_, index) => (
            { name: `${index}`, status: pick(["success", "success", "pending", "skipped", "cancelled", maybe("failure") ?? "pending"]), url: null }
          ))),
          checksStatus: maybe(pick(["none", "pending", "success", "failure"])),
        }) ?? null }),
        scripts: Array.from({ length: count(3) }, (_, index) => ({
          scriptName: `s${index}`, type: maybe(pick(["script", "service"])), hostname: "h", port: null, proxyUrl: null,
          lifecycle: pick(["running", "running", "stopped"]), health: pick([null, "healthy", "unhealthy"]),
        })),
      };
    });
    const agents = () => Array.from({ length: count(12) }, (_, index) => ({
      id: `a${String(index).padStart(2, "0")}`, provider: "mock", cwd: "/", workspaceId: maybe(pick(workspaces)?.id, 0.9), model: null, createdAt: time(),
      updatedAt: time(), lastUserMessageAt: null, status: pick(["idle", "running", "error", "closed", "initializing"]),
      activeTurn: random() < 0.3 ? { turnId: "t", startedAt: null } : null,
      capabilities: {
        supportsStreaming: true, supportsSessionPersistence: true, supportsDynamicModes: true, supportsMcpServers: true,
        supportsReasoningStream: true, supportsToolInvocations: true,
      },
      currentModeId: null, availableModes: [], persistence: null, title: null,
      pendingPermissions: random() < 0.1 ? [{ id: "p", provider: "mock", name: "n", kind: "tool" }] : [],
      backgroundWork: maybe({ count: count(2), runningCount: maybe(count(2)) }, 0.3), waitingOn: maybe(count(2), 0.3),
      requiresAttention: random() < 0.4, attentionReason: pick([null, "finished", "error", "permission"]),
      attentionTimestamp: maybe(time()) ?? null, archivedAt: maybe(time(), 0.1) ?? null, background: maybe(true, 0.1),
      labels: {
        ...(random() < 0.3 && { "paseo.parent-agent-id": pick(["a00", " a01 ", "gone", " "]) }),
        ...(random() < 0.2 && { "paseo.parent-server-id": pick([id, "host-9", ""]) }),
      },
    }));
    return {
      id, projects, workspaces, labels: some(LABELS.slice(0, 5), 0.4).map((name) => ({ name: app.normalizeWorkspaceLabelName(name), color: "red" })),
      isOnline: random() < 0.8, agents: [agents(), ...some([agents(), agents()], 0.5)],
      hasTold: random() < 0.9, isConnected: random() < 0.8, hasTimes: random() < 0.9, addsWorkspaces: random() < 0.6, addsLoose: random() < 0.5,
    };
  });

  const told = hosts.filter(({ hasTold }) => hasTold);
  const allSessions = told.map((host) => {
    let activity;
    for (const agents of host.agents) {
      const own = new Map(agents.map((agent) => [agent.id, app.normalizeAgentSnapshot(agent, host.id)]));
      activity = app.buildWorkspaceAgentActivityIndex(own, activity);
    }
    return {
      serverId: host.id, workspaceAgentActivity: activity,
      projects: [...host.projects].sort((a, b) => (a.projectId < b.projectId ? -1 : 1)).map(app.normalizeProjectDescriptor),
      workspaces: new Map(host.workspaces.map((one) => [one.id, app.normalizeWorkspaceDescriptor(one)])),
    };
  });
  const structured = (workspaceSort, sessions = allSessions) => app.buildWorkspaceStructure({
    sessions: sessions.map((one) => ({ ...one, workspaces: one.workspaces.values() })), workspaceSort,
  });

  const keysOfProjects = structured().projects.map(({ viewKey }) => viewKey);
  const keys = hosts.flatMap(({ id, workspaces }) => workspaces.map((one) => `${id}:${one.id}`));
  const shuffled = (list, chance) => some(list, chance).map((one) => [random(), one]).sort(([a], [b]) => a - b).map(([, one]) => one);
  let order = {
    projects: shuffled([...keysOfProjects, "gone"], pick([0, 0.6])), pinned: shuffled([...keys, "host-0:gone"], pick([0, 0.6])),
    workspaces: Object.fromEntries(some(keysOfProjects, 0.6).map((key) => [key, shuffled(keys, 0.5)])),
  };
  const facts = new Map();
  // With numbers of its own, so that the rest of the story stays as it is.
  const randomOfHosts = randomFrom(seed + 0x5eed);
  const hostFilters = () => {
    const chance = [0, 0, 0.5][Math.floor(randomOfHosts() * 3)];
    return [...hosts.map(({ id }) => id), "gone"].filter(() => randomOfHosts() < chance);
  };
  const looks = Array.from({ length: 5 }, () => {
    const groupMode = pick(["project", "project", "status", "none"]);
    const workspaceSort = pick(["manual", "created", "lastPrompt", "status", "statusChange"]);
    const showBackground = random() < 0.4;
    const groups = [...STATES, "no-project", "all"];
    const folded = {
      pinned: random() < 0.2, workspaces: random() < 0.15, projects: some(keysOfProjects, pick([0, 0.4])), groups: some(groups, pick([0, 0.4])),
    };
    const whole = some(["pinned", ...(groupMode === "project" ? [...keysOfProjects, "no-project"] : groups)], pick([0, 0.5]));
    const selected = maybe(pick(keys)) ?? null;
    const projectFilter = some([...keysOfProjects, "gone"], pick([0, 0, 0.3, 0.6]));
    const labelFilter = [...new Set(some(LABELS, pick([0, 0, 0.2, 0.5])).map(app.workspaceLabelKey))];

    const hostFilter = hostFilters();

    // What the app's own hooks do between the parts that are used here.
    const matched = hosts.filter(({ id }) => hostFilter.includes(id));
    const seenHosts = matched.length > 0 ? matched : hosts;
    const seen = seenHosts.filter(({ hasTold }) => hasTold);
    const sessions = allSessions.filter(({ serverId }) => seen.some(({ id }) => id === serverId));
    const hasTimes = seen.every((host) => host.hasTimes);
    const projectSort = app.resolveProjectSort(workspaceSort);
    const sort = groupMode === "project" && (projectSort === "manual" || hasTimes) ? projectSort : undefined;
    const place = () => app.createSidebarWorkspacePlacementSelector()({
      ...(({ projects, unownedWorkspaceKeys }) => ({ projects, unownedWorkspaceKeys }))(app.composeWorkspaceStructure({
        structure: structured(sort, sessions), projectOrder: order.projects,
        workspaceOrderByProject: sort === "manual" ? order.workspaces : undefined,
      })),
      serverIds: seen.map(({ id }) => id),
    });
    const before = structuredClone(order);
    const updates = app.computeSidebarOrderUpdates({
      projects: place().projects, persistedProjectOrder: order.projects,
      getWorkspaceOrder: sort === "manual" ? (key) => order.workspaces[key] ?? [] : undefined,
    });
    order = {
      ...order, projects: updates.projectOrder ?? order.projects,
      workspaces: { ...order.workspaces, ...Object.fromEntries(updates.workspaceOrders.map((one) => [one.projectViewKey, one.order])) },
    };
    const list = place();
    const all = app.buildSidebarWorkspaceEntries({ placements: list.workspaces, sessions });
    const activeProjects = app.resolveActiveProjectFilters(projectFilter, new Set(list.projects.map(({ viewKey }) => viewKey)));
    const activeLabels = app.resolveActiveLabelFilter({
      filter: { labels: labelFilter }, projection: { hosts }, workspaces: all.values(),
    }).labels;
    const ofProjects = app.filterWorkspacesByProjects({ workspaces: [...all.values()], projectFilters: activeProjects });
    const wanted = app.filterWorkspacesByLabels({ workspaces: ofProjects.filter((one) => showBackground || !one.background), labels: activeLabels });
    const entries = new Map(wanted.map((one) => [one.workspaceKey, one]));
    const isSeen = ({ workspaceKey }) => entries.has(workspaceKey);
    const projects = list.projects.filter(({ viewKey }) => activeProjects.length === 0 || activeProjects.includes(viewKey)).flatMap((project) => {
      const workspaces = project.workspaces.filter(isSeen);
      const wasEmpty = activeLabels.length === 0 && project.workspaces.length === 0;
      return workspaces.length > 0 || wasEmpty ? [{ ...project, workspaces }] : [];
    });
    const unownedWorkspaces = activeProjects.length > 0 ? [] : list.unownedWorkspaces.filter(isSeen);
    const placed = [...projects.flatMap((project) => project.workspaces), ...unownedWorkspaces];
    const pinned = placed.filter(({ workspaceKey }) => entries.get(workspaceKey).pinnedAt);
    const hadSome = list.projects.length > 0 || list.unownedWorkspaces.length > 0;
    const { sections, shortcuts } = app.buildSidebarProjection({
      projects, unownedWorkspaces, workspaceEntriesByKey: entries, projectNamesByViewKey: list.projectNamesByViewKey,
      pinnedKeys: {
        pinnedWorkspaceKeys: pinned.map(({ workspaceKey }) => workspaceKey),
        pinnedAtByKey: Object.fromEntries(pinned.map(({ workspaceKey }) => [workspaceKey, entries.get(workspaceKey).pinnedAt])),
      },
      pinnedWorkspaceOrder: order.pinned, groupMode, workspaceSort, workspaceSortSupported: hasTimes,
      pinnedCollapsed: folded.pinned, workspacesCollapsed: folded.workspaces, collapsedProjectKeys: new Set(folded.projects),
      collapsedWorkspaceGroupKeys: new Set(folded.groups), t, expanded: new Set(whole), badges: new Map(), icons: new Map(),
      pinning: new Set(), allServerIds: hosts.map(({ id }) => id),
      connected: new Set(hosts.filter(({ isConnected }) => isConnected).map(({ id }) => id)),
      capabilities: new Map(hosts.map((host) => (
        [host.id, { workspaceMultiplicity: host.addsWorkspaces, projectlessWorkspaces: host.addsLoose }]
      ))),
      hasActiveFilter: hostFilter.length > 0 || activeProjects.length > 0 || activeLabels.length > 0, sidebarFilterEmpty: hadSome && projects.length === 0 && unownedWorkspaces.length === 0,
      isInitialLoad: !hadSome && seen.length < seenHosts.length,
    });

    const target = (own) => own && `${own.serverId}:${own.workspaceId}`;
    const [serverId, workspaceId] = selected?.split(":") ?? [];
    const beside = (delta) => target(app.getRelativeSidebarShortcutTarget({
      targets: shortcuts.shortcutTargets, currentTarget: selected && { serverId, workspaceId }, delta,
    }));
    const row = (own) => own && { key: own.key, project: own.project?.name ?? null };
    const display = {
      items: some(ROW_ITEMS, 0.6), checks: pick(["iconAndText", "icon", "none"]), title: pick(["title", "branch"]),
    };
    /** What each row shows below its title. */
    const details = [];
    const describeDetails = ({ key, project }) => {
      const own = all.get(key);
      const { labels: known } = hosts.find(({ id }) => id === own.serverId);
      const labels = (own.labels ?? []).flatMap((name) => known.find((one) => app.workspaceLabelKey(one.name) === app.workspaceLabelKey(name)) ?? []);
      const items = app.selectMetaRowItems({
        currentBranch: own.currentBranch, projectName: project?.name ?? null, hasHostBadge: false, prHint: own.prHint,
        serviceSummary: app.selectWorkspaceServiceSummary(own.scripts), labels, checksDisplay: display.checks,
        visible: Object.fromEntries(ROW_ITEMS.map((item) => [item, display.items.includes(item)])),
      });
      const title = app.resolveSidebarWorkspacePrimaryLabel({ workspace: own, workspaceTitleSource: display.title });
      details.push([key, title, ...items.map(({ kind, label, name, labels }) => [kind, name ?? label ?? labels?.map((one) => one.name) ?? null])]);
    };
    const describe = (section) => {
      const seen = app.resolveSidebarGroupVisibility(section.rows, selected);
      const { header } = section;
      for (const own of [seen.leading, ...seen.items]) if (own) describeDetails(own);
      return {
        title: header?.title ?? null, isFolded: header?.collapsed ?? false, state: header?.mark?.status ?? null, canAdd: Boolean(header?.create),
        offersFirst: section.body.some(({ kind }) => kind === "create"),
        empty: section.body.find(({ kind }) => kind === "empty")?.view ?? null,
        leading: row(seen.leading), rows: seen.items.map(row),
        more: seen.more && { isOpen: seen.more.expanded, hidden: seen.more.hiddenCount },
        groups: section.body.filter(({ kind }) => kind === "sections").flatMap(({ items }) => items.map(describe)),
      };
    };
    const shown = sections.map(describe);
    const sortChoice = app.resolveSidebarSort(groupMode, workspaceSort);
    for (const own of all.values()) facts.set(own.workspaceKey, {
      key: own.workspaceKey, name: own.name, state: own.statusBucket, since: own.statusEnteredAt?.getTime() ?? null, branch: own.currentBranch,
      waits: own.waitingOn, heartbeats: own.heartbeatCount, service: service(own.scripts),
      change: own.prHint && { number: own.prHint.number, state: own.prHint.state, checks: checks(own.prHint) },
    });
    return {
      groupMode, workspaceSort, showBackground, folded, whole, selected, hostFilter, projectFilter, labelFilter, display, order: before,
      shown: {
        sections: shown, details, projects: order.projects, workspaces: order.workspaces,
        choices: {
          projects: list.projects.map((project) => [project.viewKey, project.projectName]), activeProjects, activeLabels, hasTimes,
          sort: sortChoice, sorts: app.offeredSidebarSorts(groupMode), needTimes: app.offeredSidebarSorts(groupMode).filter(app.sortNeedsHostSortTimes),
        },
      },
      reached: { all: shortcuts.shortcutTargets.map(target), next: beside(1), previous: beside(-1) },
    };
  });
  return { seed, hosts, facts: [...facts.values()], looks };
}

const stories = Array.from({ length: Number(values.lists) }, (_, index) => story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} lists, ${stories.flatMap(({ hosts }) => hosts).flatMap(({ workspaces }) => workspaces).length} workspaces`);
