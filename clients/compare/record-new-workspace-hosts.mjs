// Lets daemons come and go in random ways while the page for a new workspace is open, and writes down which of them the
// original app takes for it. The Rust client has to take the same: see paseo-workspaces/tests/new_workspace_hosts.rs.
//
//   node record-new-workspace-hosts.mjs <Paseo's source, at the version of the port> <file> [--stories 80] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals: [source, file], values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});

const app = await buildApp(source, `
  export * from "@/screens/new-workspace-initial-context";
  export { hostProjectFromWorkspace } from "@/projects/host-project-model";
  export { buildWorkspaceStructure } from "@/projects/workspace-structure";
`);

const random = randomFrom(Number(values.seed));
const often = (share = 0.5) => random() < share;
const below = (end) => Math.floor(random() * end);
const pick = (all) => all[below(all.length)];

const HOSTS = ["one", "two", "three", "four"];
const STATUSES = ["idle", "connecting", "online", "online", "offline", "error"];

/** The same id can be another project on another daemon. */
function project() {
  const id = `p${below(3)}`;
  return {
    projectId: id,
    projectDisplayName: pick(["App", "Site", "Tool"]),
    projectRootPath: `/repos/${id}`,
    projectKind: pick(["git", "directory", "directory"]),
    ...(often(0.4) && { projectKey: pick(["remote:a", "remote:b"]) }),
  };
}

function host(serverId) {
  const own = Array.from({ length: pick([0, 1, 1, 2, 3]) }, project);
  const projects = [...new Map(own.map((one) => [one.projectId, one])).values()];
  return { serverId, status: pick(STATUSES), addsWorkspaces: often(0.3), projects };
}

function lastWorkspace() {
  const own = project();
  return {
    host: pick(HOSTS),
    projectId: often(0.9) ? own.projectId : null,
    projectKind: own.projectKind,
    projectRootPath: own.projectRootPath,
    projectKey: own.projectKey,
  };
}

/** What the page tells the app's own rules, and what they say. */
function chosen(all, { wanted, last }, state) {
  const structure = app.buildWorkspaceStructure({
    sessions: all.map(({ serverId, projects }) => ({ serverId, projects, workspaces: [] })),
  });
  const allServerIds = all.map((one) => one.serverId);
  const { projectKey, ...workspace } = last ?? {};
  const input = {
    allServerIds,
    routeServerId: wanted ?? "",
    lastActiveProject: allServerIds.includes(last?.host)
      ? app.hostProjectFromWorkspace({
          serverId: last.host,
          workspace: { id: "w", projectDisplayName: "", project: projectKey && { projectKey }, ...workspace },
        })
      : null,
    projects: structure.projects,
    hostConnectionStatusByServerId: new Map(all.map((one) => [one.serverId, one.status])),
    workspaceMultiplicityByServerId: new Map(all.map((one) => [one.serverId, one.addsWorkspaces])),
  };
  const next = app.resolveNewWorkspaceInitialServerId(input);
  // From here on as in `useNewWorkspaceHostSelector`, which the app doesn't export.
  state.automatic = state.automatic === undefined
    ? next
    : app.resolveNewWorkspaceAutomaticServerId({ ...input, currentServerId: state.automatic, nextServerId: next });
  return allServerIds.includes(state.picked) ? state.picked : state.automatic;
}

function story() {
  let all = HOSTS.filter(() => often(0.75)).map(host);
  const start = { wanted: often(0.2) ? pick(HOSTS) : null, last: often(0.6) ? lastWorkspace() : null };
  const state = {};
  const steps = [{ all, chosen: chosen(all, start, state) }];
  for (let count = 3 + below(8); count > 0; count--) {
    const kind = random();
    let picked;
    if (kind < 0.1 && all.length > 0) {
      picked = pick(all).serverId;
      state.picked = picked;
    } else if (kind < 0.2) {
      const id = pick(HOSTS);
      const others = all.filter((one) => one.serverId !== id);
      all = others.length < all.length ? others : [...all, host(id)];
    } else {
      all = all.map((one) => {
        if (often(0.4)) return { ...one, status: pick(STATUSES) };
        return often(0.2) ? { ...host(one.serverId), status: one.status } : one;
      });
    }
    steps.push({ all, picked, chosen: chosen(all, start, state) });
  }
  return { ...start, steps };
}

const stories = Array.from({ length: Number(values.stories) }, story);
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
