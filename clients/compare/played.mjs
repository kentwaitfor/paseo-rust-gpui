// What every recording needs: a clock and chance that the story decides.

// The original leaves some failures of its own calls to nobody.
process.on("unhandledRejection", () => {});

export const settle = () => new Promise((resolve) => setImmediate(resolve));

/** A clock that only moves when the story says so. The wall clock can run ahead, as in a sleep. */
export const clock = {
  steady: 0,
  slept: 0,
  timers: new Map(),
  next: 1,
  set(act, wait = 0) {
    const id = clock.next++;
    clock.timers.set(id, { due: clock.steady + Math.max(1, wait), act });
    return { id, unref() {}, ref() {}, [Symbol.toPrimitive]: () => id };
  },
  clear(timer) {
    clock.timers.delete(timer?.id ?? timer);
  },
  async advance(time) {
    const end = clock.steady + time;
    for (;;) {
      let first;
      for (const entry of clock.timers) if (!first || entry[1].due < first[1].due) first = entry;
      if (!first || first[1].due > end) break;
      clock.steady = first[1].due;
      clock.timers.delete(first[0]);
      first[1].act();
      await settle();
    }
    clock.steady = end;
  },
};
/** Puts it in the place of the real one. */
export function playTheClock() {
  globalThis.setTimeout = clock.set;
  globalThis.clearTimeout = clock.clear;
  globalThis.setInterval = () => ({ unref() {} });
  globalThis.clearInterval = () => {};
  const now = () => 1_000_000 + clock.steady + clock.slept;
  globalThis.Date = class extends Date {
    constructor(...time) {
      super(...(time.length > 0 ? time : [now()]));
    }

    static now = now;
  };
  performance.now = () => clock.steady;
}

/** Always the same numbers for the same seed (mulberry32). */
export function randomFrom(seed) {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
}
