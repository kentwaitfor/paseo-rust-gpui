// Gives random hosts, with their workspaces, agents and archives, to the original's own command center, and writes down
// which rows it makes of them. The Rust client has to make the same: see paseo-command-center-contents/tests/rows.rs.
//
//   node record-command-center-rows.mjs <Paseo's source, at the version of the port> <file> [--worlds 60] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { worlds: { type: "string", default: "60" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;

const now = (globalThis.now = { hosts: [] });
const app = await buildApp(source, `
  export { archivedAgentResult, useWorkspaceRows } from "@/command-center/command-center";
  export { normalizeProjectDescriptor, normalizeWorkspaceDescriptor, useSessionStore } from "@/stores/session-store";
  export { normalizeAgentSnapshot } from "@/utils/agent-snapshots";
  export { en } from "@/i18n/resources/en";
`, {
  // Each world is drawn once.
  react: partly(`
    useMemo: (make) => make(), useCallback: (act) => act, useRef: (current) => ({ current }), useState: (first) => [first], useEffect() {},
    useSyncExternalStore: (_, get) => get(), memo: (part) => part`),
  "@/runtime/host-runtime": partly(`
    useHosts: () => globalThis.now.hosts, useHostRuntimeConnectionStatuses: () => new Map(),
    getHostRuntimeStore: () => ({ getVersion: () => 0, getSnapshot: () => null, subscribeAll: () => () => {} })`),
  "@/projects/icons": partly("useProjectIcons: () => new Map()"),
}, [], { "command-center.tsx": ["archivedAgentResult", "useWorkspaceRows"] });

const NAMES = ["api", "API", "Api 2", "api 10", "fix (a)", "zoo", "a b", "1", "01", "Main"];
const TITLES = [null, "", " ", "New agent", " new AGENT ", "Fix it", " Fix it ", "Look", "api"];
const URLS = [
  "https://github.com/a/b/pull/12", "https://git.example.com/a/b/-/merge_requests/7/diffs", "https://example.com/pull", "https://example.com/issues/5",
];
const START = Date.UTC(2026, 0, 1);

/** What is the same for each agent. It stands once in the file. */
const AGENT = {
  cwd: "/", model: null, createdAt: new Date(START).toISOString(), lastUserMessageAt: null, currentModeId: null, availableModes: [],
  persistence: null, pendingPermissions: [], labels: {},
  capabilities: {
    supportsStreaming: true, supportsSessionPersistence: true, supportsDynamicModes: true, supportsMcpServers: true,
    supportsReasoningStream: true, supportsToolInvocations: true,
  },
};

function world(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const below = (end) => Math.floor(random() * end);
  const many = (most, make) => Array.from({ length: below(most + 1) }, (_, index) => make(index));
  const time = () => new Date(START + below(12) * 60_000).toISOString();

  const hosts = Array.from({ length: pick([1, 1, 2, 3]) }, (_, index) => {
    const projects = many(4, (index) => ({
      projectId: `p${index}`, projectKey: maybe(`remote:github.com/team/${pick(["one", "two", "three"])}`, 0.6), projectDisplayName: pick(NAMES),
      projectCustomName: pick([undefined, null, "", "My own", "Another"]), projectRootPath: `/work/p${index}`, projectKind: pick(["git", "directory"]),
    }));
    const workspaces = many(8, (index) => {
      const project = pick([...projects, undefined]);
      return {
        id: `w${index}`, projectId: project?.projectId ?? pick([null, null, "unknown"]), projectDisplayName: project?.projectDisplayName ?? null,
        projectCustomName: null, projectRootPath: project?.projectRootPath ?? null, workspaceDirectory: `/work/w${index}`,
        projectKind: project?.projectKind ?? null, workspaceKind: "worktree", name: pick(NAMES), title: pick([undefined, null, "", "Its own title"]),
        background: maybe(true, 0.3), status: "done", statusEnteredAt: pick([undefined, null, time()]), archivingAt: maybe(time(), 0.1) ?? null,
        activityAt: null, scripts: [], branch: pick([undefined, null, "main", "HEAD", ""]), gitRuntime: maybe({ currentBranch: pick([null, "own", "HEAD"]) }),
        githubRuntime: maybe({ pullRequest: maybe({
          url: pick(URLS), number: maybe(1 + below(99)), title: "", state: "open", baseRefName: "main", headRefName: "x", isMerged: false,
        }) ?? null }),
      };
    });
    const agents = many(12, (index) => ({
      id: `a${String(index).padStart(2, "0")}`, provider: pick(["claude", "codex"]), workspaceId: maybe(pick(workspaces)?.id, 0.9), updatedAt: time(),
      status: pick(["idle", "running"]), activeTurn: maybe({ turnId: "t", startedAt: null }, 0.3) ?? null, title: pick(TITLES),
      archivedAt: maybe(time(), 0.1) ?? null, background: maybe(true, 0.1),
    }));
    const archive = many(4, (index) => ({
      workspaceId: `x${index}`, projectId: pick([null, "gone", ...projects.map((one) => one.projectId)]), projectName: pick([null, "Old name"]),
      name: pick(NAMES), branch: pick([null, "", "main"]), archivedAt: time(),
      agents: many(3, (index) => ({ id: `b${index}`, title: pick(TITLES), provider: "pi" })),
    }));
    const past = many(3, (index) => ({ id: `c${index}`, title: pick(TITLES), provider: "claude", archivedAt: time() }));
    return { id: `host-${index}`, name: pick(["Laptop", "Tower"]), projects, workspaces, agents, archive, past };
  });

  now.hosts = hosts.map(({ id, name }) => ({ serverId: id, label: name }));
  // The Rust client keeps them by their ids.
  const byId = (list) => [...list].sort((a, b) => ((a.projectId ?? a.id) < (b.projectId ?? b.id) ? -1 : 1));
  app.useSessionStore.setState({
    sessions: Object.fromEntries(hosts.map((host) => [host.id, {
      projects: new Map(byId(host.projects).map((one) => [one.projectId, app.normalizeProjectDescriptor(one)])),
      workspaces: new Map(host.workspaces.map((one) => [one.id, app.normalizeWorkspaceDescriptor(one)])),
      agents: new Map(host.agents.map((one) => [one.id, app.normalizeAgentSnapshot({ ...AGENT, ...one }, host.id)])),
    }])),
  });
  const rows = app.useWorkspaceRows(true);
  const agent = ({ id, title, provider }) => [id, title, provider];
  const row = (one) => ({
    key: [one.serverId, one.workspaceId], title: one.title, subtitle: one.subtitle, project: one.project && [one.project.viewKey, one.project.name],
    number: one.changeRequestNumber, at: one.activityAt?.getTime() ?? null, agents: one.agents.map(agent), background: one.background,
  });
  const archived = hosts.flatMap((host) => host.archive.map((one) => {
    const { workspaceId, projectId, archivedAt, ...rest } = one;
    const through = maybe(pick(one.agents)) ?? null;
    const workspace = { ...rest, key: `${host.id}:${workspaceId}`, serverId: host.id, workspaceId, projectKey: projectId, archivedAt: new Date(archivedAt) };
    const made = rows.archivedResult({ kind: "archived-workspace", workspace, matchedAgent: through });
    return { through: through?.id ?? null, shows: made.matchedAgent && agent(made.matchedAgent), ...row(made) };
  }));
  const past = hosts.flatMap((host) => host.past.map(({ archivedAt, ...one }) => {
    const agent = { ...one, serverId: host.id, workspaceId: "w0", archivedAt: new Date(archivedAt) };
    return app.archivedAgentResult(agent, app.en.agentList.fallbackTitle).title;
  }));
  return { hosts, rows: rows.active.map(row), archived, past };
}

const lines = [JSON.stringify(AGENT)];
for (let index = 0; index < Number(values.worlds); index++) lines.push(JSON.stringify(world(Number(values.seed) * 100_000 + index)));
writeFileSync(file, `${lines.join("\n")}\n`);
