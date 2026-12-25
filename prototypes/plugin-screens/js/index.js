import { fireTimer } from "./environment.js";
import { dispatch } from "./renderer.js";
import { answer, load, mount, select, update } from "./plugin.js";

/** All that Rust calls. What goes in and out is JSON. */
globalThis.__plugin = {
  load: (source, id, state) => JSON.stringify(load(source, id, JSON.parse(state))),
  mount,
  select,
  update: (state) => update(JSON.parse(state)),
  dispatch: (id, name, event) => dispatch(id, name, JSON.parse(event)),
  answer: (id, error) => answer(id, error ?? null),
  fireTimer,
};
