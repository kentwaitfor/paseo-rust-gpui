// Searches in the archives of random hosts with the original's own search, and writes down what it lists and what it asks
// the hosts. The Rust client has to do the same: see paseo-archive/tests/search.rs.
//
//   node record-archive.mjs <Paseo's source, at the version of the port> <file> [--stories 120] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { clock, playTheClock, randomFrom, settle } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "120" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;

/** What the app knows, who wants to hear of it, and what it asked the hosts. */
const now = (globalThis.now = { state: { sessions: {} }, hosts: [], heads: () => null, listeners: new Set(), asks: null });
const hear = "const hear = (tell) => { globalThis.now.listeners.add(tell); return () => globalThis.now.listeners.delete(tell); };";

const app = await buildApp(source, `
  export { createArchivedAgentSource } from "@/archived-agents/internal/source";
  export { createArchivedWorkspaceSource } from "@/archived-workspaces/internal/source";
  export { holdLatestArchivedWorkspaces } from "@/archived-workspaces/internal/preview";
  export { useHoldArchivedWorkspaceHeads } from "@/archived-workspaces/internal/head";
  export { createSearchSession } from "@/search";
`, {
  react: partly("useEffect: (act) => { globalThis.now.stop = act(); }"),
  "@/hooks/use-app-visible": partly("useAppVisible: () => true"),
  "@/runtime/host-runtime": partly(`
    useHosts: () => globalThis.now.hosts,
    getHostRuntimeStore: () => ({
      getHosts: () => globalThis.now.hosts, subscribeAll: hear,
      getClient: (id) => globalThis.now.clients[id] ?? null,
      getSnapshot: (id) => ({ connectionStatus: globalThis.now.clients[id] ? "online" : "offline" }),
    }),`, hear),
  "@/stores/session-store": partly("useSessionStore: use", `
    ${hear}
    const use = (select) => select(globalThis.now.state);
    use.getState = () => globalThis.now.state;
    use.subscribe = (tell) => {
      let before = globalThis.now.state;
      return hear(() => { const last = before; before = globalThis.now.state; tell(before, last); });
    };`),
  "@/sync": partly(`hostRuntimeSyncHost: (id) => id, createHostSyncStore: ({ host, args }) => ({
    getSnapshot: () => ({ data: globalThis.now.heads(host, args.workspaceId) }), subscribe: hear,
  })`, hear),
});
playTheClock();

const START = Date.UTC(2026, 0, 1);
const iso = (at) => new Date(at).toISOString();
const NAMES = ["Fix the login", "login page", "Rename label", "relabel", "main", "babysit builds", "Über", "a", "Paseo", "paseo web"];
const TITLES = [...NAMES, null, "", "Login"];
const TYPED = ["", "", " ", "l", "lo", "log", "login", "logn", "label", "paseo", "paseo lo", "old", "old 1", "a", "\ufefflogin ", "nothing", "main"];
const REASONS = ["No answer", "The host is gone"];

/** The host "h1" can have many more archived workspaces. They would make the story long. */
const old = (at) => ({ host: "h1", id: `old${at}`, name: `old ${at}`, project: null, project_id: null, branch: null, at: START - at * 1000, agents: [] });

const plain = ({ host, id, name, project, project_id, branch, at, agents }) => ({
  key: `${host}:${id}`, workspaceId: id, name, projectName: project, projectId: project_id, branch, archivedAt: iso(at), agents,
});
/** The middle of a long list says little. */
const short = (list) => (list.length > 24 ? [...list.slice(0, 10), `and ${list.length - 20} more`, ...list.slice(-10)] : list);

async function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (chance = 0.5) => random() < chance;
  const below = (end) => Math.floor(random() * end);

  const hosts = ["h1", "h2", "h3"].slice(0, 1 + below(3));
  let agents = 0;
  const archived = Array.from({ length: 3 + below(8) }, (_, index) => ({
    host: pick(hosts), id: `w${index}`, name: pick(NAMES), project: pick([null, "Paseo", "site"]), project_id: pick([null, "p1"]),
    branch: pick([null, "main", "fix/login"]), at: START + (1 + below(8)) * 60_000,
    agents: Array.from({ length: below(4) }, () => ({ id: `a${agents++}`, title: pick(TITLES), provider: "claude" })),
    background: maybe(0.3),
  }));
  const places = ["o1", "o2"].flatMap((id) => hosts.map((host) => ({ host, id, background: maybe(0.2) })));
  const loose = Array.from({ length: 10 }, (_, index) => {
    const place = pick(places);
    return { host: place.host, workspace: place.id, id: `b${index}`, title: pick(TITLES), provider: "codex", at: START + below(8) * 60_000 };
  });
  const newestFirst = (list) => [...list].sort((a, b) => b.at - a.at || (a.id < b.id ? -1 : 1));

  const world = {
    hosts: hosts.map((id) => ({ id, online: maybe(0.8), workspaces: pick(["workspaces", "workspaces", "workspaces", "history", "nothing"]), lists_agents: maybe(0.8), tells_latest: maybe(0.8) })),
    /** By host: these archived ones, then so many old ones, of which each `every`th is in the background. */
    workspaces: {}, agents: {}, back: [], back_agents: [],
  };
  const tellWorkspaces = (host) => {
    const own = newestFirst(archived.filter((one) => one.host === host && maybe(0.8))).map((one) => one.id);
    const many = host === "h1" && maybe(0.4);
    world.workspaces[host] = { rows: own, old: many ? pick([20, 98, 100, 130, 200]) : 0, every: pick([2, 3, 1000]), is_all: maybe(0.4) };
  };
  const tellAgents = ({ host, id }) => {
    const own = newestFirst(loose.filter((one) => one.host === host && one.workspace === id && maybe(0.8)));
    world.agents[`${host}:${id}`] = { rows: own.map((one) => one.id), is_all: maybe(0.4) };
  };
  for (const host of hosts) if (maybe(0.7)) tellWorkspaces(host);
  for (const place of places) if (maybe(0.7)) tellAgents(place);

  /** What was asked and not answered yet, by its text. The original can ask the same twice, and lets one of them go. */
  const open = new Map();
  let asked = new Set();
  const ask = (query) => new Promise((resolve, reject) => {
    const text = JSON.stringify(query);
    asked.add(text);
    open.set(text, [...(open.get(text) ?? []), { resolve, reject }]);
  });

  const show = () => {
    const heads = {};
    now.hosts = world.hosts.map(({ id }) => ({ serverId: id }));
    now.clients = {};
    const sessions = {};
    for (const host of world.hosts) {
      if (host.online) {
        now.clients[host.id] = {
          listArchivedWorkspaces: ({ limit, query, includeBackground, before }) => ask({
            kind: "workspaces", host: host.id, typed: query ?? null, background: includeBackground,
            before: before ? [Date.parse(before.archivedAt), before.workspaceId] : null, limit,
          }),
          fetchAgentHistory: ({ filter, search, page }) => ask(filter ? {
            kind: "agents", host: host.id, workspace: filter.workspaceId, typed: search ?? null,
            background: filter.includeBackground ?? false, after: page.cursor ?? null, limit: page.limit,
          } : { kind: "history", host: host.id, typed: search }),
        };
      }
      sessions[host.id] = {
        serverInfo: { features: {
          workspaceArchiveList: host.workspaces === "workspaces", agentHistorySearch: host.workspaces === "history",
          archiveHeads: host.tells_latest, archivedAgentsFilter: host.lists_agents,
        } },
        workspaces: new Map([
          ...places.filter((place) => place.host === host.id).map((place) => [place.id, { background: place.background }]),
          ...world.back.filter((key) => key.startsWith(`${host.id}:`)).map((key) => [key.split(":")[1], {}]),
        ]),
        agents: new Map(world.back_agents.filter((id) => loose.find((one) => one.id === id).host === host.id).map((id) => [id, { archivedAt: null }])),
      };
      const told = world.workspaces[host.id];
      if (told) {
        const own = told.rows.map((id) => archived.find((one) => one.id === id));
        const items = own.map((one) => ({ ...plain(one), background: one.background }));
        for (let at = 0; at < told.old; at++) items.push({ ...plain(old(at)), background: at % told.every === 1 });
        heads[host.id] = { items, meta: { complete: told.is_all, hasOlder: !told.is_all } };
      }
    }
    for (const [key, told] of Object.entries(world.agents)) {
      const items = told.rows.map((id) => loose.find((one) => one.id === id)).map((one) => ({ ...one, archivedAt: iso(one.at) }));
      heads[key] = { items, meta: { complete: told.is_all, hasOlder: !told.is_all } };
    }
    now.heads = (host, workspace) => heads[workspace ? `${host}:${workspace}` : host] ?? null;
    now.state = { sessions };
    for (const tell of [...now.listeners]) tell();
  };

  show();
  app.useHoldArchivedWorkspaceHeads();
  const session = app.createSearchSession({ sources: [app.createArchivedAgentSource(), app.createArchivedWorkspaceSource()] });
  const previewAll = maybe();
  const preview = app.holdLatestArchivedWorkspaces({ includeBackground: previewAll, onChange() {} });
  const quiet = async () => { for (let turn = 0; turn < 6; turn++) await settle(); };
  await quiet();

  const seen = () => {
    const { rows, pending, landed, hasMore, loadingMore, errors } = session.getSnapshot();
    const key = ({ value }) => (value.kind === "archived-agent"
      ? `${value.serverId}:${value.workspaceId}/${value.id}`
      : `${value.workspace.key}${value.matchedAgent ? ` by ${value.matchedAgent.id}` : ""}`);
    const all = {
      wants: [...asked].map((text) => JSON.parse(text)), rows: short(rows.map(key)), pending, landed, older: hasMore, loads: loadingMore,
      failures: errors.map(({ source: from, message }) => [from === "archived-agents" ? "agents" : "workspaces", message]),
      preview: short(preview.get().map((one) => one.key)),
    };
    asked = new Set();
    return all;
  };
  const start = structuredClone({ previewAll, world });
  const steps = [];
  let page = 0;
  for (let step = 0; step < 14; step++) {
    let does;
    const chance = random();
    if (step === 0 || chance < 0.25) {
      const place = maybe(0.6) ? pick(places) : null;
      does = { ask: { typed: pick(TYPED), background: maybe(), agents_of: place && [place.host, place.id] } };
      session.ask(does.ask.typed, {
        includeBackground: does.ask.background, agentsOf: place && { serverId: place.host, workspaceId: place.id },
      });
    } else if (chance < 0.6 && open.size > 0) {
      const text = pick([...open.keys()]);
      const query = JSON.parse(text);
      const waiting = open.get(text);
      open.delete(text);
      if (maybe(0.2)) {
        does = { fails: query, reason: pick(REASONS) };
        for (const { reject } of waiting) reject(new Error(does.reason));
      } else if (query.kind === "workspaces") {
        const own = newestFirst(archived.filter((one) => one.host === query.host && maybe(0.6)));
        const olds = query.host === "h1" && query.before && maybe() ? Array.from({ length: 1 + below(4) }, () => 90 + below(60)) : [];
        const has_more = maybe() && own.length + olds.length > 0;
        does = { answers: query, rows: own.map((one) => one.id), olds, has_more };
        for (const { resolve } of waiting) resolve({ workspaces: [...own, ...olds.map(old)].map(plain), hasMore: has_more });
      } else if (query.kind === "agents") {
        const own = newestFirst(loose.filter((one) => one.host === query.host && one.workspace === query.workspace && maybe(0.6)));
        const after = maybe() ? `page ${page++}` : null;
        does = { answers: query, rows: own.map((one) => one.id), after };
        const entries = own.map(({ at, ...one }) => ({ agent: { ...one, archivedAt: iso(at) } }));
        for (const { resolve } of waiting) resolve({ entries, pageInfo: { hasMore: after !== null, nextCursor: after } });
      } else {
        const past = Array.from({ length: below(6) }, (_, index) => ({
          id: `c${index}`, title: pick(TITLES), provider: "pi", workspace: pick([null, "w0", "w1", "x1", "x2", "o1"]), workspace_name: pick([null, "", ...NAMES]),
          project: pick(["Paseo", "site"]), project_id: "p1", branch: pick([null, "main"]), folder: pick(["/work/login", "C:\\work\\a\\", "/"]),
          active: START + below(5) * 1000, archived: maybe(0.6) ? START + below(5) * 1000 : null,
        }));
        does = { answers: query, past };
        const entries = past.map((one) => ({
          agent: {
            id: one.id, title: one.title, provider: one.provider, workspaceId: one.workspace ?? undefined, cwd: one.folder, status: "idle", labels: {},
            createdAt: iso(START), updatedAt: iso(one.active), archivedAt: one.archived && iso(one.archived),
          },
          project: {
            projectKey: one.project_id, projectName: one.project, workspaceName: one.workspace_name,
            checkout: { cwd: one.folder, isGit: one.branch !== null, currentBranch: one.branch },
          },
        }));
        for (const { resolve } of waiting) resolve({ entries, pageInfo: { hasMore: false } });
      }
    } else if (chance < 0.72) {
      does = { older: maybe(0.7) ? "all" : "workspaces" };
      session.loadMore(does.older === "all" ? undefined : ["archived-workspaces"]);
    } else if (chance < 0.85) {
      does = { waits: pick([100, 200]) };
      await clock.advance(does.waits);
    } else {
      const host = pick(world.hosts);
      const place = pick(places);
      const toggle = (list, one) => (list.includes(one) ? list.splice(list.indexOf(one), 1) : list.push(one));
      const what = below(6);
      if (what === 0) host.online = !host.online;
      if (what === 1) host[pick(["tells_latest", "lists_agents"])] = maybe();
      if (what === 2) tellWorkspaces(host.id);
      if (what === 3) tellAgents(place);
      if (what === 4) toggle(world.back, pick([...archived.map((one) => `${one.host}:${one.id}`), "h1:old3"]));
      if (what === 5) toggle(world.back_agents, pick(loose).id);
      does = { world: structuredClone(world) };
      show();
    }
    await quiet();
    steps.push({ does, sees: seen() });
  }
  session.close();
  preview.release();
  now.stop?.();
  now.listeners.clear();
  clock.timers.clear();
  return { archived, places, loose, start, steps };
}

const lines = [];
for (let index = 0; index < Number(values.stories); index++) lines.push(JSON.stringify(await story(Number(values.seed) * 100_000 + index)));
writeFileSync(file, `${lines.join("\n")}\n`);
