// What a browser or React Native gives a program and the bare engine does not. It has to run before anything else.
// `__native` comes from Rust.

const native = globalThis.__native;

function describe(value) {
  if (value instanceof Error) return `${value.name}: ${value.message}\n${value.stack ?? ""}`;
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
}

const say = (level) => (...parts) => native.log(level, parts.map(describe).join(" "));
globalThis.console = {
  log: say("info"), info: say("info"), debug: say("debug"), trace: say("debug"), warn: say("warn"), error: say("error"),
};

const told = new Set();
/** Says once, by name, that something is missing. */
export function unsupported(name) {
  if (told.has(name)) return;
  told.add(name);
  native.log("unsupported", name);
}

const timers = new Map();
let lastTimer = 0;
function start(callback, wait, repeat, args) {
  const id = ++lastTimer;
  const time = Math.max(0, Number(wait) || 0);
  timers.set(id, { run: () => callback(...args), every: repeat ? Math.max(1, time) : null });
  native.setTimer(id, time);
  return id;
}
globalThis.setTimeout = (callback, wait, ...args) => start(callback, wait, false, args);
globalThis.setInterval = (callback, wait, ...args) => start(callback, wait, true, args);
globalThis.setImmediate = (callback, ...args) => start(callback, 0, false, args);
globalThis.requestAnimationFrame = (callback) => start(() => callback(performance.now()), 16, false, []);
globalThis.clearTimeout = (id) => void timers.delete(id);
globalThis.clearInterval = globalThis.clearTimeout;
globalThis.clearImmediate = globalThis.clearTimeout;
globalThis.cancelAnimationFrame = globalThis.clearTimeout;

/** Rust calls it when the time has come. A timer that was cleared is no longer here. */
export function fireTimer(id) {
  const timer = timers.get(id);
  if (!timer) return;
  if (timer.every === null) timers.delete(id);
  else native.setTimer(id, timer.every);
  timer.run();
}

globalThis.queueMicrotask ??= (callback) => void Promise.resolve().then(callback);
globalThis.global = globalThis;
globalThis.self = globalThis;

/** As much of an AbortController as plugins and queries need. */
class AbortSignal {
  aborted = false;
  reason = undefined;
  onabort = null;
  #listeners = new Set();
  addEventListener = (type, listener) => void (type === "abort" && this.#listeners.add(listener));
  removeEventListener = (_type, listener) => void this.#listeners.delete(listener);
  throwIfAborted() {
    if (this.aborted) throw this.reason;
  }
  _abort(reason) {
    if (this.aborted) return;
    this.aborted = true;
    this.reason = reason ?? Object.assign(new Error("This operation was aborted"), { name: "AbortError" });
    const event = { type: "abort", target: this };
    this.onabort?.(event);
    for (const listener of [...this.#listeners]) (listener.handleEvent ?? listener).call(listener, event);
  }
}
globalThis.AbortSignal ??= AbortSignal;
globalThis.AbortController ??= class AbortController {
  signal = new AbortSignal();
  abort = (reason) => this.signal._abort(reason);
};
