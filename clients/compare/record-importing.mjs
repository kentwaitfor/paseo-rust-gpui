// Imports made-up sessions with the sheet of the original app, and writes down what it shows after each step. The Rust
// client has to show the same: see paseo-workspaces/tests/importing.rs. No provider and no daemon is asked.
//
//   node record-importing.mjs <Paseo's source, at the version of the port> <file> [--stories 60] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom, settle } from "./played.mjs";

const { positionals: [source, file], values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } },
});

/** As much of React as one component without children needs. An effect runs after the drawing, if something changed. */
const REACT = `
  const kept = (make) => {
    const { slots } = globalThis.drawing;
    const at = globalThis.drawing.at++;
    if (!(at in slots)) slots[at] = make();
    return slots[at];
  };
  const same = (one, other) => one !== undefined && one.length === other.length && one.every((value, at) => Object.is(value, other[at]));
  export const useState = (first) => {
    const slot = kept(() => ({ value: typeof first === "function" ? first() : first }));
    slot.set ??= (next) => {
      const value = typeof next === "function" ? next(slot.value) : next;
      if (!Object.is(value, slot.value)) [slot.value, globalThis.drawing.again] = [value, true];
    };
    return [slot.value, slot.set];
  };
  export const useRef = (first) => kept(() => ({ current: first }));
  export const useMemo = (make, needs) => {
    const slot = kept(() => ({}));
    if (!same(slot.needs, needs)) [slot.value, slot.needs] = [make(), needs];
    return slot.value;
  };
  export const useCallback = (call, needs) => useMemo(() => call, needs);
  export const useEffect = (act, needs) => {
    const slot = kept(() => ({}));
    if (!same(slot.needs, needs)) [slot.needs] = [needs, globalThis.drawing.effects.push(act)];
  };
  export default {};
`;

/** What the sheet uses of react-query: its lists, and the one import. */
const QUERIES = `
  const text = (key) => JSON.stringify(key);
  const begins = (key, start) => text(key.slice(0, start.length)) === text(start);
  export const queryOptions = (options) => options;
  export class QueryClient {
    all = new Map();
    seen = [];
    imports = null;
    entry(key) {
      if (!this.all.has(text(key))) this.all.set(text(key), { key, data: undefined, run: 0, isFetching: false, isOutdated: false });
      return this.all.get(text(key));
    }
    getDefaultOptions() { return { queries: { staleTime: Infinity } }; }
    getQueryCache() { return { get: (hash) => this.all.get(hash) }; }
    getQueryData(key) { return this.all.get(text(key))?.data; }
    fetch({ queryKey, queryFn }) {
      const entry = this.entry(queryKey);
      const run = ++entry.run;
      entry.isFetching = true;
      void queryFn().then((data) => {
        if (entry.run === run) Object.assign(entry, { data, isFetching: false, isOutdated: false });
      });
    }
    isStale({ queryKey, staleTime }) {
      const entry = this.entry(queryKey);
      return entry.data === undefined || entry.isOutdated || staleTime({ state: entry, queryHash: text(queryKey) }) === 0;
    }
    observe(queries) {
      const before = new Set(this.seen.map(({ queryKey }) => text(queryKey)));
      this.seen = queries.filter(({ enabled }) => enabled);
      for (const query of this.seen) {
        if (!before.has(text(query.queryKey)) && !this.entry(query.queryKey).isFetching && this.isStale(query)) this.fetch(query);
      }
    }
    invalidateQueries({ queryKey, refetchType }) {
      for (const entry of this.all.values()) if (begins(entry.key, queryKey)) entry.isOutdated = true;
      if (refetchType !== "none") this.refetchQueries({ queryKey });
    }
    refetchQueries({ queryKey }) {
      for (const query of this.seen) if (begins(query.queryKey, queryKey)) this.fetch(query);
    }
  }
  export const useQueryClient = () => globalThis.queries;
  export const useQueries = ({ queries }) => {
    const client = globalThis.queries;
    client.observe(queries);
    return queries.map(({ queryKey, placeholderData }) => {
      const { data, isFetching } = client.entry(queryKey);
      const shown = data ?? placeholderData();
      const isPending = shown === undefined;
      return { data: shown, isFetching, isPending, isLoading: isPending && isFetching, isPlaceholderData: data === undefined && !isPending };
    });
  };
  export const useMutation = ({ mutationFn }) => {
    const client = globalThis.queries;
    client.imports ??= { isPending: false, isError: false };
    return {
      ...client.imports,
      mutate(variables) {
        client.imports = { isPending: true, isError: false, variables };
        void mutationFn(variables).then(
          () => (client.imports = { isPending: false, isError: false }),
          () => (client.imports = { isPending: false, isError: true }),
        );
      },
    };
  };
`;

const app = await buildApp(source, `
  export { ImportSessionSheet } from "@/components/import-session-sheet";
  export { QueryClient } from "@tanstack/react-query";
  export { i18n } from "@/i18n/i18next";
  export { formatDirectoryLabel, resolveDirectoryLabel } from "@/components/import-session-sheet-view-model";
  export { isSameWorkspacePath } from "@/utils/workspace-identity";
`, {
  react: REACT,
  "react/jsx-runtime": `
    export const Fragment = "Fragment";
    export const jsx = (type, props) => ({ type, props });
    export const jsxs = jsx;
  `,
  "@tanstack/react-query": QUERIES,
  "react-native": `export const Pressable = "Pressable"; export const Text = "Text"; export const View = "View";`,
  "react-native-unistyles": partly("useUnistyles: () => ({ theme: nothing }), StyleSheet: { create: () => nothing }"),
  "react-i18next": `export const useTranslation = () => ({ t: globalThis.say });`,
  "@/i18n/i18next": `export const i18n = { t: (key, values) => globalThis.say(key, values) };`,
  "@/components/adaptive-modal-sheet": `export const AdaptiveModalSheet = "Sheet"; export const SheetHeaderIconButton = "IconButton";`,
  "@/components/ui/button": `export const Button = "Button";`,
  "@/components/ui/combobox": `export const Combobox = "Combobox"; export const ComboboxItem = "ComboboxItem";`,
  "@/components/ui/loading-spinner": `export const LoadingSpinner = "Spinner";`,
  "@/components/provider-icons": `export const useProviderIcon = () => "Icon"; export const useProviderIcons = () => () => "Icon";`,
  "@/components/import-session-list": `export const ImportSessionList = "List";`,
  "@/hooks/use-time-ago": `export const useTimeAgo = (date) => date.toISOString();`,
  "@/hooks/use-debounced-value": `export const useDebouncedValue = () => globalThis.host.pausedAt;`,
  "@/hooks/use-providers-snapshot": `
    export const useProvidersSnapshot = (_, { cwd }) => ({ entries: globalThis.host.providers.get(cwd), supportsSnapshot: globalThis.host.can.lists });
  `,
  "@/projects/host-projects": `export const useHostProjects = () => globalThis.host.projects;`,
  "@/runtime/host-features": `
    export const useHostFeature = (_, name) => (name === "importSessionSearch" ? globalThis.host.can.searches : globalThis.host.can.fills);
  `,
  "@/runtime/host-runtime": `export const useHosts = () => [{ serverId: "srv", label: "Host" }];`,
}, ["import-session-sheet.tsx"]);

const { en } = await buildApp(source, `export { en } from "@/i18n/resources/en";`);
globalThis.say = (key, given = {}) => {
  const text = key.split(".").reduce((all, part) => all[part], en);
  return text.replace(/\{\{(\w+)\}\}/g, (_, name) => given[name]);
};

const chance = randomFrom(Number(values.seed));
const random = (below) => Math.floor(chance() * below);
const pick = (list) => list[random(list.length)];
const some = (list, most) => Array.from({ length: random(most + 1) }, () => pick(list));
const often = () => random(5) > 0;

const FOLDERS = ["/srv/app", "/srv/app/", "/srv/app/.worktrees/one", "/srv/application", "/srv", "/", "", "/srv//app", "C:\\Work\\App", "c:/work/app/sub", "C:\\Work\\App\\\\sub\\", "C:\\", "\\\\server\\share\\App", "//SERVER/share/app/x", "\\\\?\\C:\\Work\\App", "\\\\?\\UNC\\server\\share\\App", "\\\\server\\", "//", "/srv/Ünicode/ü", "C:\\İx\\y", "relative/a", " ", "/srv/app//deep"];
const PROVIDERS = ["one", "two", "Three"];
const NAMES = [null, "", "  ", "A title", " Around ", "ä"];
const TEXTS = ["", " ", "fix", " fix ", "zzz"];

function session(provider) {
  return {
    providerId: provider, providerLabel: provider, providerHandleId: `h${random(60)}`, cwd: pick(FOLDERS), title: pick(NAMES),
    firstPromptPreview: pick(NAMES), lastPromptPreview: pick(NAMES), lastActivityAt: new Date(1_760_000_000_000 + random(50) * 1000).toISOString(),
  };
}

const providers = () => PROVIDERS.filter(() => random(4) > 0).map((provider) => ({ provider, ...(random(3) ? { label: pick(["", `The ${provider}`]) } : {}), ...(random(3) ? { enabled: often() } : {}) }));
const abilities = () => ({ lists: random(8) > 0, searches: often(), fills: random(8) > 0 });

/** All parts of what was drawn, with what the small components of the sheet's file draw. */
function* parts(drawn) {
  if (Array.isArray(drawn)) for (const one of drawn) yield* parts(one);
  if (typeof drawn !== "object" || drawn === null || Array.isArray(drawn)) return;
  const { type, props } = drawn;
  if (typeof type === "function") yield* parts(small(type, props));
  else {
    yield { type, props };
    yield* parts(props.children);
    if (type === "Sheet") yield* parts([props.header.subtitle, props.header.actions]);
    if (type === "List") {
      yield* parts(props.header);
      for (const row of props.data) yield* parts(props.renderItem(row));
      yield* parts(props.footer);
    }
  }
}

/** The components inside have no state of their own. */
function small(component, props) {
  const outer = globalThis.drawing;
  globalThis.drawing = { slots: [], at: 0, effects: [] };
  try {
    return component(props);
  } finally {
    globalThis.drawing = outer;
  }
}

const words = (drawn) => [...parts(drawn)].filter(({ type }) => type === "Text").map(({ props }) => [props.children].flat().join(""));

async function story() {
  const scope = pick([null, null, { workspaceId: "wks", cwd: pick(FOLDERS.filter((folder) => folder.trim())) }]);
  const projects = some(FOLDERS, 4).map((folder, at) => ({ iconWorkingDir: folder, projectName: `P${at}` }));
  const host = { pausedAt: "", providers: new Map(), can: abilities(), projects };
  Object.assign(globalThis, { host, queries: new app.QueryClient() });
  const lists = [];
  let importing = null;
  let done = [];
  const client = {
    fetchRecentProviderSessions: (asked) => new Promise((resolve, reject) => lists.push({ asked, resolve, reject })),
    importAgent: (asked) => new Promise((resolve, reject) => {
      done.push(["import", asked.providerId, asked.providerHandleId, asked.cwd, asked.workspaceId ?? null]);
      importing = { resolve, reject };
    }),
  };
  let isOpen = false;
  let isConnected = true;
  let typed = "";
  const slots = [];
  const draw = () => {
    for (;;) {
      globalThis.drawing = { slots, at: 0, effects: [], again: false };
      const drawn = app.ImportSessionSheet({
        visible: isOpen, client: isConnected ? client : null, serverId: "srv", cwd: scope?.cwd, workspaceId: scope?.workspaceId,
        onClose: () => (isOpen = false), onImported: () => {}, onImportedAgent: () => {},
      });
      const { effects, again } = globalThis.drawing;
      for (const act of effects) act();
      if (!again && !globalThis.drawing.again) return drawn;
    }
  };
  const show = async () => {
    let drawn;
    for (let count = 0; count < 3; count++) {
      drawn = draw();
      await settle();
    }
    const all = [...parts(drawn)];
    const named = (start) => all.filter(({ props }) => props.testID?.startsWith(start));
    const one = (name) => all.find(({ props }) => props.testID === name)?.props;
    const sheet = one("import-session-sheet");
    const errors = one("import-session-provider-errors");
    const rows = named("import-session-session-").map(({ props }) => {
      const texts = words(props.children);
      return [props.testID.slice("import-session-session-".length), props.disabled, ...texts];
    });
    const options = all.find(({ type }) => type === "Combobox")?.props;
    const notices = new Set(Object.values(en.importSession.status).filter((text) => !text.includes("{{")));
    return {
      parts: { all, one, sheet, options },
      shown: {
        scope: words([sheet.header.subtitle])[0], search: sheet.header.search !== undefined, busy: one("import-session-refresh").busy,
        choices: options?.options.map(({ id, label }) => [id, label]) ?? null, chosen: options?.value ?? null,
        notices: all.filter(({ type, props }) => type === "Text" && notices.has(props.children)).map(({ props }) => props.children),
        errors: errors ? [errors.children].flat().map(({ props: { row } }) => [row.provider, words(small(errors.children[0].type, { row, onRetry() {} })), row.retrying]) : [],
        rows, more: one("import-session-load-more")?.disabled ?? null, empty: named("import-session-empty-state").flatMap(({ props }) => words(props.children))[0] ?? null,
        asked: lists.map(({ asked }) => [asked.cwd ?? null, asked.query ?? "", asked.limit, asked.providers[0]]), done,
      },
    };
  };
  const steps = [];
  const start = { scope, projects: projects.map(({ iconWorkingDir, projectName }) => [iconWorkingDir, projectName]), can: host.can };
  for (let count = 20 + random(20); count > 0; count--) {
    done = [];
    const { parts: { all, one, sheet, options } } = await show();
    const row = () => {
      const keys = all.filter(({ props }) => props.testID?.startsWith("import-session-session-") && !props.disabled);
      return keys.length ? ["import", pick(keys).props.testID.slice("import-session-session-".length)] : ["none"];
    };
    const answer = () => {
      if (lists.length === 0) return ["none"];
      const at = random(lists.length);
      const { asked: { limit, providers: [provider] } } = lists[at];
      if (random(5) === 0) return ["answer", at, null, pick(["No answer", " "])];
      const entries = Array.from({ length: pick([0, 1, 3, limit, limit]) }, () => session(provider));
      const wrong = random(6) === 0 ? { providerErrors: [{ provider: pick(PROVIDERS), message: pick(["Not signed in", ""]) }] } : {};
      return ["answer", at, { entries, ...(random(3) ? { filteredAlreadyImportedCount: random(3) } : {}), ...wrong }];
    };
    const step = steps.length === 0 || (!isOpen && random(3)) ? ["open"] : pick([
      answer, answer, answer, answer, answer, () => ["text", pick(TEXTS)], () => ["pause"], () => ["pause"],
      () => ["providers", pick([null, scope?.cwd ?? null]), providers()], () => ["providers", scope?.cwd ?? null, providers()],
      () => (one("import-session-show-all") ? ["all"] : ["none"]), () => (one("import-session-load-more")?.disabled === false ? ["more"] : ["none"]),
      () => ["refresh"], () => ["close"], () => (random(3) ? ["none"] : ["connection", !isConnected]), row, row,
      () => (options ? ["choose", pick(options.options).id] : ["none"]),
      () => { const retry = pick(all.filter(({ props }) => props.testID?.startsWith("import-session-retry-") && !props.loading)); return retry ? ["retry", retry.props.testID.slice("import-session-retry-".length)] : ["none"]; },
      () => (importing ? ["imported", often()] : ["none"]), () => (importing ? ["imported", often()] : ["none"]),
    ])();
    const [what, value, more, why] = step;
    // Nobody can press anything in a sheet that is closed.
    if (!isOpen && !["open", "answer", "providers", "connection", "imported"].includes(what)) continue;
    if (what === "open") isOpen = true;
    else if (what === "close") [isOpen, typed, host.pausedAt] = [false, "", ""];
    else if (what === "answer") {
      const [{ resolve, reject }] = lists.splice(value, 1);
      if (more) resolve(more);
      else reject(new Error(why));
    } else if (what === "text") {
      if (sheet.header.search) sheet.header.search.onChange((typed = value));
    } else if (what === "pause") host.pausedAt = typed;
    else if (what === "providers") host.providers.set(value, more);
    else if (what === "all") one("import-session-show-all").onPress();
    else if (what === "more") one("import-session-load-more").onPress();
    else if (what === "refresh") one("import-session-refresh").onPress();
    else if (what === "retry") one(`import-session-retry-${value}`).onPress();
    else if (what === "connection") isConnected = value;
    else if (what === "choose") options.onSelect(value);
    else if (what === "import") one(`import-session-session-${value}`).onPress();
    else if (what === "imported") {
      if (value) importing.resolve({ id: "agent", cwd: "/srv" });
      else importing.reject(new Error("No"));
      importing = null;
    }
    if (what === "none") continue;
    await settle();
    if (!isOpen) [typed, host.pausedAt] = ["", ""];
    const { shown } = await show();
    steps.push({ step, shown });
  }
  const folder = pick(FOLDERS);
  const other = pick(FOLDERS);
  const known = projects.map(({ iconWorkingDir, projectName }) => ({ rootPath: iconWorkingDir, name: projectName }));
  const folders = { folder, other, label: app.formatDirectoryLabel(app.resolveDirectoryLabel(folder, known)), same: app.isSameWorkspacePath(folder, other) };
  return { ...start, steps, folders };
}

const stories = [];
for (let count = Number(values.stories); count > 0; count--) stories.push(await story());
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories`);
