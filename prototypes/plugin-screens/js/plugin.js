// Runs a plugin's bundle as Paseo's `evaluate.ts` does, and shows what it adds.

import * as React from "react";
import * as ReactJsxRuntime from "react/jsx-runtime";
import * as ReactQuery from "@tanstack/react-query";
import * as Zod from "zod";
import * as shared from "@getpaseo/plugin";
import * as client from "@getpaseo/plugin/client";
import {
  PaseoApiProvider, PluginClientStateProvider, PluginComposerProvider, PluginComposersProvider, PluginRpcProvider,
} from "@getpaseo/plugin/client/host";
import { unsupported } from "./environment.js";
import { ComposerPill, components, Surroundings } from "./paseo.js";
import { h, reactNative, withGaps } from "./react-native.js";
import { act, createRoot } from "./renderer.js";

const native = globalThis.__native;
const waiting = new Map();
let lastCall = 0;

/** Asks Rust for something. Rust answers later. */
function call(name, input) {
  return new Promise((resolve, reject) => {
    waiting.set(++lastCall, { resolve, reject });
    native.call(lastCall, name, JSON.stringify(input));
  });
}

/** `output` is JSON, or empty if there is nothing to say. */
export function answer(id, error, output) {
  const call = waiting.get(id);
  waiting.delete(id);
  if (error !== null) call?.reject(new Error(error));
  else call?.resolve(output ? JSON.parse(output) : undefined);
}

const later = (promise) => void promise.catch((error) => console.error(error));
const toast = {
  show: (message, options) => later(call("toast", { message, ...options })),
  error: (message) => later(call("toast", { message, variant: "error" })),
  dismiss: () => later(call("toast", {})),
};

const ui = withGaps("@getpaseo/plugin/client/ui", components(call));
const modules = {
  react: React,
  "react/jsx-runtime": ReactJsxRuntime,
  "react-native": reactNative,
  "@tanstack/react-query": ReactQuery,
  zod: Zod,
  "@getpaseo/plugin": shared,
  "@getpaseo/plugin/client": withGaps("@getpaseo/plugin/client", { ...client }),
  "@getpaseo/plugin/client/ui": ui,
  "@getpaseo/plugin/client/react-native": ui,
};

function find(name) {
  if (Object.hasOwn(modules, name)) return modules[name];
  throw new Error(`Module "${name}" is not available in plugin client code`);
}

let host;
const listeners = new Set();
const listen = (listener) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const added = {};
const roots = new Map();

/** Takes over a new state, but keeps the parts that are the same, so that nothing is drawn again for them. */
function read(next) {
  for (const name in host) if (JSON.stringify(host[name]) === JSON.stringify(next[name])) next[name] = host[name];
  if (host?.composer !== next.composer || !host) composers = next.composer ? [composer(next.composer)] : [];
  if (host?.agents !== next.agents || !host) snapshot = { workspaces: [], agents: next.agents ?? [], projects: [], terminals: [] };
  host = next;
}

let composers = [];
const composer = (state) => ({
  ...state,
  setPrompt: (text) => later(call("composer.setPrompt", { text })),
  insertText: (text) => later(call("composer.insertText", { text })),
  focus: () => call("composer.focus", {}),
  setMetadata: (patch) => call("composer.setMetadata", { patch }),
  setOptions: (patch) => call("composer.setOptions", { patch }),
});
const composersSource = { subscribe: (_selector, listener) => listen(listener), resolve: () => composers };

let snapshot;
const nothing = () => null;
const stateSource = {
  subscribe: listen,
  getSnapshot: () => snapshot,
  getAgent: (ref) => snapshot.agents.find(({ id }) => id === (typeof ref === "string" ? ref : ref.id)) ?? null,
  getWorkspace: nothing, getProject: nothing, getTerminal: nothing,
};

const agentList = () => ({ entries: snapshot.agents.map((agent) => ({ agent })) });
/** The daemon's API, as much as the plugins here use. */
const paseo = withGaps("paseo", {
  observeEvents: () => () => {},
  agents: withGaps("paseo.agents", {
    list: async ({ subscribe } = {}) => ({
      ...agentList(),
      ...(subscribe && {
        subscription: {
          subscribe({ snapshot }) {
            snapshot(agentList());
            return listen(() => snapshot(agentList()));
          },
          release: async () => {},
        },
      }),
    }),
    subscribe: () => () => {},
    ref: (id) => withGaps("paseo.agents.ref", { id, send: (text) => call("agent.send", { id, text }) }),
  }),
});

/** What the app shows has changed. */
export function update(next) {
  read(next);
  act(() => {
    for (const listener of [...listeners]) listener();
    for (const show of roots.values()) show();
  });
}

export function load(source, id, state) {
  read(state);
  const context = new Proxy(
    {
      composers: () => composers,
      paseo,
      openScreen: (input) => later(call("openScreen", input)),
      openPanel: (id, target) => later(call("openPanel", { id, ...target })),
      subscribe: listen,
    },
    {
      get(target, name) {
        if (name in target || typeof name !== "string") return target[name];
        if (/^(add|on)[A-Z]/.test(name)) return (contribution) => add(name, contribution);
        unsupported(`client.${name}`);
      },
    },
  );
  const evaluate = (0, eval)(`(\n${source}\n)\n//# sourceURL=paseo-plugin://${encodeURIComponent(id)}/index.client.js`);
  const contribute = evaluate(find).default;
  if (typeof contribute !== "function") throw new Error(`Plugin ${id} must default export a function`);
  if (typeof contribute(context) !== "function") throw new Error(`Plugin ${id} contribution must return a cleanup function`);
  return Object.entries(added).flatMap(([kind, items]) =>
    items.map(({ id, kind: type, title }) => ({ kind, id: id ?? type, title: typeof title === "string" ? title : null })),
  );
}

/** What a plugin adds may come, change and go at any time. */
function add(kind, contribution) {
  const items = (added[kind] ??= []);
  const at = () => items.indexOf(contribution);
  items.push(contribution);
  const show = () => act(() => roots.forEach((show) => show()));
  if (host && roots.size) show();
  const remove = () => {
    if (at() < 0) return;
    items.splice(at(), 1);
    show();
  };
  return Object.assign(remove, {
    remove,
    update(patch) {
      if (at() < 0) return;
      const next = { ...contribution, button: { ...contribution.button, ...patch } };
      items[at()] = next;
      contribution = next;
      show();
    },
  });
}

const rpc = (name, input) => call("rpc", { name, input });
const noSubscriptions = () => {
  unsupported("subscriptions to the plugin's server");
  return () => {};
};

class Boundary extends React.Component {
  state = { error: null };
  static getDerivedStateFromError = (error) => ({ error });
  render() {
    const { error } = this.state;
    return error ? h("Missing", { name: `This plugin failed: ${error.message}` }) : this.props.children;
  }
}

const queries = new ReactQuery.QueryClient();

/** All that surrounds each thing a plugin draws. */
function surround(key, title, child) {
  return h(Boundary, { key },
    h(Surroundings.Provider, { value: surroundings(title) },
      h(ReactQuery.QueryClientProvider, { client: queries },
        h(PaseoApiProvider, { paseo },
          h(PluginRpcProvider, { invoke: rpc, subscribe: noSubscriptions },
            h(PluginClientStateProvider, { source: stateSource },
              h(PluginComposersProvider, { source: composersSource },
                composers[0] ? h(PluginComposerProvider, { composer: composers[0] }, child) : child)))))));
}

const known = new Map();
function surroundings(title) {
  const before = known.get(title);
  if (before?.colors === host.colors) return before;
  const value = { colors: host.colors, toast, title };
  known.set(title, value);
  return value;
}

function props() {
  // The plugin API knows only ios, android and web here. Paseo's desktop app says web.
  return {
    theme: host.theme, host: host.host, layout: (props.layout ??= { compact: host.compact, platform: "web" }), workspaceId: "workspace", agentId: "agent",
    currentScreen: host.screen ? { screenId: host.screen, params: {} } : null,
    openScreen, navigation, params: {},
  };
}
const openScreen = (input) => later(call("openScreen", input));
const navigation = { openAgent: (input) => later(call("openAgent", { id: input.agentId ?? input.id })) };

/** Shows what the plugin added, on a surface of its own: one thing, or all of a kind. */
export function mount(surface, kind, id) {
  if (!added[kind] && id) throw new Error(`The plugin adds no ${kind} ${id}`);
  const root = createRoot(surface, (error, stack) => console.error(error, stack ?? ""));
  const show = () => {
    const items = (added[kind] ?? []).filter((item) => !id || item.id === id);
    root.render(items.map((item) => surround(item.id, item.title,
      kind === "addComposerPill" ? h(ComposerPill, { item, content: { ...props(), context: "agent" } }) : h(item.Component ?? (() => null), props()))));
  };
  roots.set(surface, show);
  show();
}

const freeze = (value) => {
  if (value && typeof value === "object" && !Object.isFrozen(value)) Object.values(Object.freeze(value)).forEach(freeze);
  return value;
};

/** Shows something of a chat, if the plugin draws such things itself. Rust draws it until then. */
export function show(surface, item, phase) {
  freeze(item);
  const transform = added.addTimelineTransformer?.filter(({ query }) => query.itemType === item.type)
    .map((transformer) => transformer.transform({ item, phase })).find((output) => output !== undefined);
  let root = rows.get(surface);
  if (!transform && !root) return;
  if (!root) rows.set(surface, (root = createRoot(surface, (error, stack) => console.error(error, stack ?? ""))));
  root.render((transform?.items ?? []).map((made, index) => {
    const renderer = added.addTimelineRenderer?.find(({ kind, version }) => kind === made.kind && version === made.version);
    const parsed = renderer?.schema.safeParse(made.data);
    if (!parsed?.success) return h("Missing", { key: index, name: "Plugin timeline item unavailable." });
    return surround(index, null, h(renderer.Component, { ...props(), timestamp: rows.start, item: { ...made, data: parsed.data } }));
  }));
}
const rows = new Map();
rows.start = new Date(0);

/** Runs an entry of the Command Center. */
export function select(id) {
  const item = added.addCommandCenterItem?.find((entry) => entry.id === id);
  if (!item) throw new Error(`The plugin adds no command ${id}`);
  later(Promise.resolve(item.onSelect({ agent: { id: "agent" }, composers: () => composers })));
}
