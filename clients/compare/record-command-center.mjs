// Types and turns in the command center with the parts of the original app that decide what is listed, and writes down
// the lines and the marked row. The Rust client has to do the same: see paseo-command-center/tests/listed.rs.
//
//   node record-command-center.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { buildCommandCenterSections } from "@/command-center/sections";
  export { projectCommandCenterRows } from "@/command-center/results";
  export { createWorkspaceRanker } from "@/command-center/workspace-search";
  export { createCommandCenterInteraction } from "@/command-center/interaction";
  export { createCommandCenterRegistry } from "@/command-center/registry";
  export { getCommandCenterListMetrics } from "@/command-center/list-metrics";
`);

const WORDS = [
  "fix", "login", "42", "fix-42-retries", "main", "rename", "workspace", "to", "top", "pull", "request", "mode", "auto", "plan", "a", "pr", "142", "new",
];
const START = Date.UTC(2026, 0, 1);
const TITLES = Object.fromEntries([
  "recentWorkspaces", "workspaces", "archived", "archivedAgents", "archivedWorkspaces", "moreArchivedAgents", "moreArchivedWorkspaces",
  "recentlyArchived", "files",
].map((name) => [name, name]));
const GROUPS = [["actions", 0], ["workspace", -1], ["agent", -0.5], ["thinking", 1.1], ["modes", 1.1]];

function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const list = (most, make) => Array.from({ length: Math.floor(random() * (most + 1)) }, (_, index) => make(index));
  const words = (most) => [pick(WORDS), ...list(most - 1, () => pick(WORDS))].join(pick([" ", " ", "-"]));
  const minute = () => START + Math.floor(random() * 6) * 60_000;
  const run = () => {};

  let numbered = 0;
  const workspace = (key, archived) => ({
    kind: "workspace", id: `workspace:${key}`, title: words(3), subtitle: [...list(2, () => words(2))].join(" · "),
    serverId: key.split(":")[0], workspaceId: key.split(":")[1], project: null,
    // Three of them would be in no order in the original, which compares them in a circle.
    changeRequestNumber: random() < 0.3 && numbered < 2 ? (numbered++, 42) : pick([null, 7000 + numbered]),
    activityAt: random() < 0.8 ? new Date(minute()) : null, agents: list(3, (index) => ({ id: `a${index}`, title: words(2), provider: "claude" })),
    matchedAgent: null, archived, background: random() < 0.2, run, openAgent: run,
  });
  const workspaces = list(8, (index) => workspace(`${pick(["one", "two"])}:w${index}`, false));
  const latestArchived = list(5, (index) => workspace(`one:x${index}`, true));
  const archived = list(4, () => pick(["agents", "workspaces"])).flatMap((source, run) => list(8, (index) => {
    const key = `one:${source[0]}${run}-${index}`;
    if (source === "agents") {
      const [serverId, agentId] = key.split(":");
      const value = { kind: "archived-agent", id: `archived-agent:${key}`, serverId, agentId, workspaceId: "w", provider: "claude", title: words(2), activityAt: new Date(minute()), run };
      return { key, value, source, placed: "later" };
    }
    const value = workspace(key, true);
    value.matchedAgent = maybe(value.agents[0]) ?? null;
    return { key, value, source, placed: "later" };
  }));

  let next = 0;
  const entry = (opens) => {
    const [group, groupRank] = pick(GROUPS);
    const presentation = random() < 0.7
      ? { kind: "action", title: words(3), subtitle: maybe(pick([words(2), ""]), 0.3), value: maybe(words(1), 0.2), sectionTitle: maybe(group, 0.8) }
      : { kind: "choice", path: [words(1), ...list(2, () => words(2))], selected: random() < 0.5 };
    return {
      id: `e${String(next++).padStart(3, "0")}`, group, groupRank, rank: pick([0, 1, 1.5, 6.5]), keywords: list(3, () => pick(WORDS)),
      visibility: pick(["always", "query"]), presentation, ...(opens ? { sublist: opens } : { run }),
    };
  };
  const lists = [
    { kind: "items", id: "models", title: "Switch model", placeholder: "Models", items: list(8, () => entry()) },
    { kind: "workspace-files", id: "files", title: "Search files", placeholder: "Files" },
  ];
  const told = [...list(14, () => entry()), ...lists.map(entry)].sort(() => random() - 0.5);
  const registry = app.createCommandCenterRegistry();
  registry.replace({ owner: { sourceId: "s", token: Symbol("s") }, contributions: told });
  const { contributions } = registry.getSnapshot();
  const sublists = Object.fromEntries(contributions.filter(({ sublist }) => sublist).map(({ sublist }) => [sublist.id, sublist]));

  const known = workspaces.map(({ serverId, workspaceId }) => ({ serverId, workspaceId }));
  const visits = [...known, { serverId: "gone", workspaceId: "w" }].sort(() => random() - 0.5).slice(0, Math.floor(random() * 9));
  const current = maybe(pick(workspaces))?.id ?? null;
  const showBackground = random() < 0.4;
  const [fontSize, isCompact, direction] = [pick([14, 16, 18, 21]), random() < 0.3, pick(["top-down", "top-down", "bottom-up"])];
  const metrics = app.getCommandCenterListMetrics(fontSize, isCompact);
  const rankWorkspaces = app.createWorkspaceRanker();

  const scrolls = [];
  const interaction = app.createCommandCenterInteraction((offset) => scrolls.push(offset));
  let taken = null;
  const view = { page: pick(["all", "all", "workspaces", "archived", "actions", "files"]), query: "", archived: 0, agents: false, files: [], arrives: "nothing" };

  const some = () => {
    const near = random() < 0.7 ? pick(WORDS) : pick(["pr 42", "#42", "!42", "MR42", "42", "pr#142", "zzz", "re", " ", ""]);
    const query = random() < 0.2 ? `${near} ${pick(WORDS)}` : near;
    return random() < 0.4 ? query.slice(0, 1 + Math.floor(random() * query.length)) : random() < 0.1 ? query.toUpperCase() : query;
  };
  /** Rows come, or a host is asked for others. */
  const arrive = () => {
    view.archived = Math.min(archived.length, view.archived + Math.floor(random() * 5));
    view.agents ||= random() < 0.1;
    if (view.page === "files") view.files = list(6, (index) => `${pick(["src/", "src/a/", ""])}${pick(WORDS)}${index}.rs`);
    view.arrives = pick(["nothing", "nothing", ...(view.page === "files" ? ["others"] : ["more", ...(view.page === "all" || view.page === "workspaces" ? ["any"] : [])])]);
  };
  const show = () => {
    const sublist = sublists[view.page] ?? null;
    const sections = app.buildCommandCenterSections({
      tab: sublist ? "all" : view.page, sublist, query: view.query, rankWorkspaces, visitOrder: visits, workspaces, archived: archived.slice(0, view.archived),
      archivedPreview: latestArchived, archivedAgentsExpanded: view.agents, showBackground, currentWorkspaceId: current, contributions,
      showAll: { archived: { kind: "show-all", id: "show-all-archived" }, archivedAgents: { kind: "show-all", id: "show-all-archived-agents" } },
      files: view.files.map((path) => ({ kind: "file", id: `file:${path}` })), titles: TITLES,
    });
    const projection = app.projectCommandCenterRows(sections, metrics, direction);
    interaction.update({
      open: true, scopeKey: view.page, deferSelectionWhileLoading: view.page === "files", followWhileLoading: view.arrives === "any",
      query: view.query, projection, loading: view.arrives !== "nothing", onConfirm: ({ id }) => (taken = id),
    });
    return projection.rows.map((row) => (row.kind === "section"
      ? [row.title ?? null, row.divider, row.height]
      : [row.key, row.result.kind === "workspace" ? (row.result.matchedAgent?.id ?? null) : null, row.height]));
  };

  const steps = [];
  const step = (what, act) => {
    const did = act();
    const lines = show();
    const { activeId, pointerHoverEnabled } = interaction.getSnapshot();
    steps.push({
      ...what, ...(did === undefined ? {} : { did }), view: { ...view, files: [...view.files] }, lines, marked: activeId, pointer: pointerHoverEnabled,
      scrolls: scrolls.splice(0), taken,
    });
    taken = null;
  };
  step({ do: "open" }, () => {});
  for (let count = 0; count < 14; count++) {
    const chance = random();
    if (chance < 0.3) {
      const query = some();
      step({ do: "type" }, () => {
        interaction.setQuery(query);
        view.query = query;
        arrive();
      });
    } else if (chance < 0.4) {
      const page = pick(["all", "workspaces", "archived", "actions", "files", "models"].filter((page) => page !== view.page));
      step({ do: "turn" }, () => {
        view.page = page;
        arrive();
      });
    } else if (chance < 0.6) {
      step({ do: "arrive" }, arrive);
    } else if (chance < 0.8) {
      const to = pick(["next", "next", "previous"]);
      step({ do: "move", to }, () => interaction.move(to));
    } else if (chance < 0.87) {
      step({ do: "confirm" }, () => void interaction.confirm(({ id }) => (taken = id)));
    } else if (chance < 0.9) {
      step({ do: "point" }, () => interaction.pointerMoved());
    } else if (chance < 0.96) {
      const height = pick([0, 90, 200, 400]);
      step({ do: "resize", height }, () => interaction.layout(height));
    } else {
      const offset = pick([0, 30, 150]);
      step({ do: "scroll", offset }, () => {
        interaction.beginManualScroll();
        interaction.scrolled(offset);
      });
    }
  }
  const plain = (one) => ({
    key: `${one.serverId}:${one.workspaceId}`, title: one.title, subtitle: one.subtitle, changeRequest: one.changeRequestNumber,
    activeAt: one.activityAt?.getTime() ?? null, agents: one.agents, through: one.matchedAgent?.id ?? null, background: one.background,
  });
  return {
    workspaces: workspaces.map(plain), latestArchived: latestArchived.map(plain),
    archived: archived.map(({ value }) => (value.kind === "workspace" ? plain(value) : { key: value.id.slice("archived-agent:".length), agent: value.title })),
    entries: told.map((one) => ({ ...one, sublist: one.sublist && { ...one.sublist } })), order: contributions.map(({ id }) => id),
    visits: visits.map(({ serverId, workspaceId }) => `${serverId}:${workspaceId}`), current: current?.slice("workspace:".length) ?? null,
    showBackground, fontSize, isCompact, up: direction === "bottom-up", steps,
  };
}

const stories = Array.from({ length: Number(values.stories) }, (_, index) => story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const steps = stories.flatMap(({ steps }) => steps);
console.log(`${stories.length} stories, ${steps.length} steps, ${steps.filter(({ taken }) => taken).length} rows taken, ${steps.filter(({ scrolls }) => scrolls.length > 0).length} times scrolled`);
