// Adds made-up projects with the parts of the original app that decide what "Add project" shows, and writes down what
// they say after each step. The Rust client has to say the same: see paseo-workspaces/tests/adding.rs.
//
//   node record-adding.mjs <Paseo's source, at the version of the port> <file> [--stories 60] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals: [source, file], values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } },
});
const app = await buildApp(source, `
  export * from "@/add-project-flow/model";
  export { buildSuggestedParentDirectories, defaultProjectLocation } from "@/add-project-flow/options";
  export { buildProjectPickerOptions } from "@/components/project-picker-options";
  export { useExistingTab } from "@/add-project-flow/existing-tab";
  export { useCloneTab } from "@/add-project-flow/clone-tab";
  export { useNewFolderTab } from "@/add-project-flow/new-folder-tab";
`, {
  react: "export const useMemo = (make) => make();",
  "@/hooks/use-debounced-value": "export const useDebouncedValue = () => globalThis.search.pausedAt;",
  "@/runtime/host-runtime": `
    export const useHostRuntimeClient = (id) => (id ? {} : null);
    export const useHostRuntimeIsConnected = (id) => globalThis.isOnline(id);
  `,
  "@/data/query": `
    export const useFetchQuery = ({ enabled }) => (enabled ? globalThis.search.ask() : globalThis.search.result());
  `,
}, ["existing-tab.tsx", "clone-tab.tsx", "new-folder-tab.tsx"]);

/** What is asked for while the user types, and the last answer. */
class Search {
  pausedAt = "";
  asked = null;
  failed = false;
  data = undefined;
  constructor(current) {
    this.current = current;
  }
  key() {
    return JSON.stringify([this.current(), this.pausedAt]);
  }
  ask() {
    if (this.asked !== this.key()) [this.asked, this.failed] = [this.key(), false];
    return this.result();
  }
  result() {
    return { isError: this.failed, data: this.data };
  }
  answer(answer) {
    if (this.asked === null) return;
    const [hostId, query] = JSON.parse(this.asked);
    if (answer === null) this.failed = true;
    else this.data = { hostId, query, items: answer.items, error: answer.error };
  }
}

const FOLDERS = ["/home/me/dev/app", "/home/me/dev/paseo", "/Users/me/src/Ünicode", "/srv/www/site", "C:\\work\\app", "\\\\server\\share", "\\\\server\\share\\a", "/", "/app", "C:\\app", "~/x y/z", " /home/me/dev/app ", "", "relative", "/home/me", "/homes/x", "a/b/"];
const TEXTS = ["", " ", "app", "pas", "APP", "/", "~", "~/", "/home/me/dev/app", "/new/one", " /new/one ", "C:\\", "c:/x", "C:x", "\\\\server", "x y", "hmda", "dev-app", "d", "zzz", "ünicode"];
const REMOTES = ["", "  ", "getpaseo/paseo", " a/b ", "a/b/c", "a/b.git", "/b", "a/", "a b/c", "paseo", "https://github.com/getpaseo/paseo", "https://github.com/getpaseo/paseo.git", "HTTPS://GitHub.com/A/B/", "https://ssh.github.com/a/b", "https://github.com/a/b/c", "https://github.com/a", "https://gitlab.com/g/s/p.git", "git@github.com:a/b.git", "git@github.com.:/a/b", "me@host:x", "a@b@c:d/e", "@h:x", "git@_bad:x/y", "git@h: ", "ssh://git@github.com:22/a/b", "ssh://git@h.example:2222/a%20b.git", "https://h.example/%zz", "https://h.example/%ff", "https://h.example/a%2Fb", "https://h.example/", "http://[::1]/a/b", "git://github.com/a/b", "file:///a/b", "ftp://h/x", "https://", "https://h_x.example/a", "https://a.example/x.git/", "https://a.example/.git"];
const NAMES = ["", " ", "new", " new ", ".", "..", "a/b", "a\\b", "C:", "c:x", "ü"];
const ABOUT = [null, "", "An app"];
const FOUND = ["getpaseo/paseo", "a/b", "A/B", "x/y.git", "manual"].map((name) => ({ id: name === "manual" ? "manual:odd" : `R_${name}`, nameWithOwner: name, cloneUrl: `https://github.com/${name}`, updatedAt: null }));

const chance = randomFrom(Number(values.seed));
const random = (below) => Math.floor(chance() * below);
const pick = (list) => list[random(list.length)];
const some = (list, most) => Array.from({ length: random(most + 1) }, () => pick(list));
const often = () => random(5) > 0;

function host(id) {
  return { serverId: id, label: `Host ${id}`, online: random(4) > 0, canAddProject: often(), canBrowse: false, canCloneGithubRepositories: often(), canSearchGithubRepositories: often(), canCreateDirectory: often() };
}
const hosts = () => ["a", "b", "c"].filter(() => random(3) > 0).map(host);

function story() {
  const recent = some(FOLDERS, 5);
  const remembered = pick([undefined, undefined, "/last/one"]);
  const first = hosts();
  const preferred = pick([undefined, "a", "b"]);
  let state = app.openAddProjectFlow({ hosts: first, preferredHostId: preferred });
  const searches = { existing: new Search(() => state.hostId), clone: new Search(() => state.hostId) };
  globalThis.isOnline = (id) => state.hosts.some((host) => host.serverId === id && host.online);
  const show = () => {
    let done = null;
    const actions = {
      openFolder: (path) => (done = ["open", path]),
      clone: ({ cloneUrl, cloneProtocol }, location) => (done = ["clone", cloneUrl, cloneProtocol ?? null, location]),
      createFolder: (name, location) => (done = ["create", name.trim(), location]),
    };
    const host = app.currentAddProjectHost(state);
    const defaultLocation = app.defaultProjectLocation({ remembered, projectPaths: recent });
    const all = { state, host, recommendedPaths: recent, defaultLocation, actions };
    const use = { existing: app.useExistingTab, clone: app.useCloneTab, "new-folder": app.useNewFolderTab }[state.tab];
    globalThis.search = searches[state.tab];
    const view = use(all);
    if (host?.online) view.primary.submit?.();
    return {
      view,
      shown: {
        host: state.hostId, choices: app.selectableAddProjectHosts(state).map((host) => host.serverId), tab: state.tab,
        rows: view.rows.map(({ id, title, subtitle }) => [id, title, subtitle]),
        active: view.rows.length > 0 && view.activeIndex >= 0 ? view.activeIndex : null, notice: view.notice && [view.notice.kind, view.notice.text],
        unavailable: view.unavailable, location: view.location === undefined ? null : [view.location, view.destination],
        wrongName: view.nameError ?? null, button: view.primary.label, wish: done, isRunning: app.isAddProjectSubmitting(state), failure: app.addProjectFailure(state),
      },
    };
  };
  const steps = [];
  const start = { hosts: first, preferred: preferred ?? null, shown: show().shown };
  for (let count = 12 + random(12); count > 0; count--) {
    const before = show();
    const list = searches[state.tab];
    const found = () => some(state.tab === "clone" ? FOUND.map((one) => ({ ...one, description: pick(ABOUT) })) : FOLDERS, 4);
    const texts = { existing: TEXTS, clone: REMOTES, "new-folder": NAMES }[state.tab];
    const step = pick([
      () => ["text", pick(texts)], () => ["text", pick(texts)], () => ["text", pick(texts)], () => ["pause"], () => ["pause"], () => ["pause"],
      () => ["answer", pick([null, { items: found(), error: pick([null, null, null, "No access"]) }])],
      () => ["answer", { items: found(), error: null }],
      () => ["tab", pick(app.ADD_PROJECT_TABS)], () => ["tab", pick(app.ADD_PROJECT_TABS)], () => ["host", pick(["a", "b", "c"])], () => ["hosts", hosts()],
      () => ["location", pick(FOLDERS)], () => ["row", pick([...before.view.rows.map((row) => row.id), "gone"])],
      () => ["move", pick(["next", "previous"])], () => ["submit"], () => ["fail", "It broke"],
    ])();
    const [what, value] = step;
    if (what === "text") state = state.tab === "new-folder" ? app.setNewFolderName(state, value) : app.setAddProjectQuery(state, value);
    else if (what === "pause") {
      searches.existing.pausedAt = state.existing.query;
      searches.clone.pausedAt = state.clone.query;
    } else if (what === "answer") {
      // As the original asks for repositories.
      if (value?.error && state.tab === "clone") value.items = [];
      list?.answer(value);
    } else if (what === "tab") state = app.selectAddProjectTab(state, value);
    else if (what === "host") state = app.selectAddProjectHost(state, value);
    else if (what === "hosts") state = app.applyAvailableAddProjectHosts(state, value);
    else if (what === "location") state = app.setAddProjectLocation(state, value);
    else if (what === "row") state = app.selectAddProjectRow(state, value);
    else if (what === "move") {
      const { rows, activeIndex } = before.view;
      if (rows.length > 0) state = app.selectAddProjectRow(state, rows[app.moveAddProjectActiveIndex(activeIndex, rows.length, value)].id);
    } else if (what === "submit") {
      if (before.shown.wish) state = app.startAddProjectSubmission(state);
    } else if (what === "fail") state = app.failAddProjectSubmission(state, value);
    steps.push({ step, shown: show().shown });
  }
  const chosen = pick(FOLDERS);
  const typed = pick(TEXTS);
  const found = some(FOLDERS, 3);
  const suggestions = [chosen, ...app.buildSuggestedParentDirectories(recent).filter((path) => path !== chosen)];
  const locations = app.buildProjectPickerOptions({ recommendedPaths: suggestions, serverPaths: found, query: typed }).map(({ kind, path }) => [path, kind === "path"]);
  return { recent, remembered: remembered ?? null, ...start, steps, locations: { chosen, typed, found, locations } };
}

const stories = Array.from({ length: Number(values.stories) }, story);
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories`);
