// Runs a plugin's bundle as Paseo's `evaluate.ts` does, and shows what it adds.

import * as React from "react";
import * as ReactJsxRuntime from "react/jsx-runtime";
import * as ReactQuery from "@tanstack/react-query";
import * as Zod from "zod";
import * as shared from "@getpaseo/plugin";
import * as client from "@getpaseo/plugin/client";
import { PluginComposersProvider, PluginRpcProvider, PaseoApiProvider } from "@getpaseo/plugin/client/host";
import { unsupported } from "./environment.js";
import { withGaps, reactNative } from "./react-native.js";
import { act, createRoot } from "./renderer.js";

const native = globalThis.__native;
const toast = {
  show: (message, options) => later(call("toast", { message, ...options })),
  error: (message) => later(call("toast", { message, variant: "error" })),
};
const ui = withGaps("@getpaseo/plugin/client/ui", { useToast: () => toast });
const clientModule = withGaps("@getpaseo/plugin/client", { ...client });
const modules = {
  react: React,
  "react/jsx-runtime": ReactJsxRuntime,
  "react-native": reactNative,
  "@tanstack/react-query": ReactQuery,
  zod: Zod,
  "@getpaseo/plugin": shared,
  "@getpaseo/plugin/client": clientModule,
  "@getpaseo/plugin/client/ui": ui,
  "@getpaseo/plugin/client/react-native": ui,
};

function find(name) {
  if (Object.hasOwn(modules, name)) return modules[name];
  throw new Error(`Module "${name}" is not available in plugin client code`);
}

let host;
const listeners = new Set();
const added = {};
const roots = new Map();
const waiting = new Map();
let lastCall = 0;

/** Asks Rust for something. Rust answers later. */
function call(name, input) {
  return new Promise((resolve, reject) => {
    waiting.set(++lastCall, { resolve, reject });
    native.call(lastCall, name, JSON.stringify(input));
  });
}

export function answer(id, error) {
  const call = waiting.get(id);
  waiting.delete(id);
  if (error === null) call?.resolve();
  else call?.reject(new Error(error));
}

const later = (promise) => void promise.catch((error) => console.error(error));
let composers = [];
function readComposers() {
  const { composer } = host;
  if (!composer) return void (composers = []);
  composers = [
    {
      ...composer,
      setPrompt: (text) => later(call("composer.setPrompt", { text })),
      insertText: (text) => later(call("composer.insertText", { text })),
      focus: () => call("composer.focus", {}),
      setMetadata: (patch) => call("composer.setMetadata", { patch }),
      setOptions: (patch) => call("composer.setOptions", { patch }),
    },
  ];
}
const composersSource = {
  subscribe(_selector, listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  resolve: () => composers,
};

/** What the host shows has changed. */
export function update(next) {
  host = next;
  readComposers();
  act(() => {
    for (const listener of [...listeners]) listener();
    for (const show of roots.values()) show();
  });
}

export function load(source, id, state) {
  host = state;
  readComposers();
  const context = new Proxy(
    {
      composers: () => composers,
      paseo: withGaps("paseo", {}),
    },
    {
      get(target, name) {
        if (name in target || typeof name !== "string") return target[name];
        if (/^(add|on)[A-Z]/.test(name)) {
          return (contribution) => {
            (added[name] ??= []).push(contribution);
            return () => {};
          };
        }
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

const rpc = () => Promise.reject(new Error("The prototype has no plugin server"));

class Boundary extends React.Component {
  state = { error: null };
  static getDerivedStateFromError = (error) => ({ error });
  render() {
    const { error } = this.state;
    return error ? React.createElement("Missing", { name: `This plugin failed: ${error.message}` }) : this.props.children;
  }
}

/** Shows one thing that the plugin added, on a surface of its own. */
export function mount(surface, kind, id) {
  const Component = added[kind]?.find((item) => item.id === id)?.Component;
  if (!Component) throw new Error(`The plugin adds no ${kind} ${id}`);
  const root = createRoot(surface, (error, stack) => console.error(error, stack ?? ""));
  const queries = new ReactQuery.QueryClient();
  const show = () => {
    const h = React.createElement;
    // The plugin API knows only ios, android and web here. Paseo's desktop app says web.
    const props = { theme: host.theme, host: host.host, layout: { compact: host.compact, platform: "web" }, workspaceId: "workspace" };
    root.render(
      h(Boundary, null,
        h(ReactQuery.QueryClientProvider, { client: queries },
          h(PaseoApiProvider, { paseo: withGaps("paseo", {}) },
            h(PluginRpcProvider, { invoke: rpc, subscribe: rpc },
              h(PluginComposersProvider, { source: composersSource }, h(Component, props)))))),
    );
  };
  roots.set(surface, show);
  show();
}

/** Runs an entry of the Command Center. */
export function select(id) {
  const item = added.addCommandCenterItem?.find((entry) => entry.id === id);
  if (!item) throw new Error(`The plugin adds no command ${id}`);
  later(Promise.resolve(item.onSelect({ agent: { id: "agent" }, composers: () => composers })));
}
