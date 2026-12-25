// Plays random stories with the parts of the original app that bring older rows into a chat, and writes down what they do.
// The Rust client has to do the same: see paseo-chat/tests/older.rs.
//
//   node record-older.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1]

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
  export { createHistoryStartPagination } from "@/agent-stream/history-start-pagination";
  export { useStreamHistoryWindow } from "@/agent-stream/use-stream-history-window";
  export { mount } from "react";
`, {
  // As much of React as one hook needs. It runs again until no state changes.
  react: `
    let state, at, effects, isStale;
    export const useMemo = (make) => make();
    export const useCallback = (own) => own;
    export const useEffect = (effect) => effects.push(effect);
    export const useState = (first) => {
      const [own, slot] = [state, at++];
      if (!(slot in own)) own[slot] = first();
      return [own[slot], (next) => {
        const value = typeof next === "function" ? next(own[slot]) : next;
        isStale ||= value !== own[slot];
        own[slot] = value;
      }];
    };
    export const mount = (hook) => {
      const own = [];
      return (input) => {
        let result;
        do {
          [state, at, effects, isStale] = [own, 0, [], false];
          result = hook(input);
          for (const effect of effects) effect();
        } while (isStale);
        return result;
      };
    };
  `,
});

/** Timers that go off when a story says so. */
const clock = { now: 0, timers: new Map(), next: 1 };
globalThis.setTimeout = (run, after) => {
  clock.timers.set(clock.next, { at: clock.now + after, run });
  return clock.next++;
};
globalThis.clearTimeout = (id) => clock.timers.delete(id);
function wait(millis) {
  const end = clock.now + millis;
  for (const [id, { at, run }] of clock.timers) {
    if (at > end) continue;
    clock.now = at;
    clock.timers.delete(id);
    run();
  }
  clock.now = end;
}

async function loading(random) {
  const pick = (list) => list[Math.floor(random() * list.length)];
  const look = (last) => random() < 0.1 ? null : {
    fromStart: pick([0, 0, 96, 97, 500]), isUnderfilled: random() < 0.3, hasOlder: random() < 0.8,
    isLoading: random() < 0.1, isReady: random() < 0.8, first: random() < 0.6 ? last?.first ?? 9 : Math.floor(random() * 9),
  };
  let seen = look();
  let answer;
  let asked = 0;
  const isVisible = random() < 0.5;
  clock.timers.clear();
  const own = app.createHistoryStartPagination({
    initiallyVisible: isVisible, changed() {}, scheduleSettle() {},
    read: () => seen && {
      distanceFromHistoryStart: seen.fromStart, isUnderfilled: seen.isUnderfilled, hasOlderHistory: seen.hasOlder,
      isLoadingOlderHistory: seen.isLoading, isReady: seen.isReady, progressKey: `${seen.first}`,
    },
    load: () => new Promise((resolve) => {
      asked += 1;
      answer = resolve;
    }),
  });
  const steps = [];
  for (let step = 0; step < 40; step += 1) {
    if (random() < 0.6) seen = look(seen);
    let action = pick(["update", "update", "scrolledUp", "drawn", "drawn", "loaded", "loaded", "failed", "wait", "reveal"]);
    const millis = action === "wait" ? pick([1000, 8000, 15_000]) : undefined;
    if (action === "update") own.update();
    if (action === "scrolledUp") own.rearm();
    if (action === "drawn" && own.state.status === "settling") own.settle();
    if (action === "reveal") own.reveal();
    if (action === "wait") wait(millis);
    if (action === "loaded" || action === "failed") {
      // An answer that is too late counts for nothing, and neither does a second one.
      if (answer && own.state.status === "loading") answer(action === "loaded");
      else action = "nothing";
      answer = undefined;
    }
    await Promise.resolve();
    await Promise.resolve();
    steps.push({ action, millis, seen, after: { status: own.state.status, isVisible: own.state.visible, asked } });
  }
  return { isVisible, steps };
}

async function widening(random) {
  let seq = 1000;
  let turn = 0;
  const row = (id) => {
    if (random() < 0.15) turn += 1;
    const kind = random() < 0.1 ? "user_message" : "assistant_message";
    return { kind, id: `${id}`, text: "a", timestamp: new Date(0), ...(random() < 0.9 && { turnId: `${turn}` }) };
  };
  const many = (most) => Math.floor(random() * most);
  const rows = (count) => Array.from({ length: count }, () => row(seq++));
  let items = random() < 0.3 ? [] : rows(many(90));
  const render = app.mount(app.useStreamHistoryWindow);
  const steps = [];
  for (let step = 0; step < 15; step += 1) {
    const chance = random();
    if (chance < 0.2) items = [...items, ...rows(many(5))];
    else if (chance < 0.4) items = [...rows(many(40)), ...items];
    else if (chance < 0.45) items = items.slice(0, many(items.length + 1));
    else if (chance < 0.5) items = rows(many(60));
    const input = { items, loadRemoteOlder: () => false };
    const window = render(input);
    const action = random() < 0.4 ? "widen" : random() < 0.4 ? "reveal" : "look";
    const id = action === "reveal" ? (items[many(items.length)]?.id ?? "none") : undefined;
    const did = action !== "look" && window.revealLoadedHistory(id);
    steps.push({
      rows: items.map(({ kind, id, turnId }) => [id, turnId, kind === "user_message"].join()), action, id, did,
      before: window.start, after: render(input).start,
    });
  }
  return { steps };
}

const lines = [];
for (let index = 0; index < Number(values.stories); index += 1) {
  const random = randomFrom(Number(values.seed) * 100_000 + index);
  lines.push(`${JSON.stringify({ loading: await loading(random), widening: await widening(random) })}\n`);
}
writeFileSync(file, lines.join(""));
console.log(`${lines.length} stories`);
