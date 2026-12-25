import { fireTimer } from "./environment.js";
import { dispatch } from "./renderer.js";
import { answer, load, mount, select, show, update } from "./plugin.js";

/** All that Rust calls. What goes in and out is JSON. */
globalThis.__plugin = {
  load: (source, id, state) => JSON.stringify(load(source, id, JSON.parse(state))),
  mount: (surface, kind, id) => mount(surface, kind, id ?? null),
  select,
  show: (surface, item, phase) => show(surface, JSON.parse(item), phase),
  update: (state) => update(JSON.parse(state)),
  dispatch: (id, name, event) => dispatch(id, name, JSON.parse(event)),
  answer: (id, error, output) => answer(id, error ?? null, output ?? null),
  fireTimer,
};
