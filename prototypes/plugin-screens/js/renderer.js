// A React renderer that draws nothing. It writes down what changes in the tree, and Rust gets all changes of one
// commit at once. Functions stay here: Rust only learns which ones a node has.

import Reconciler from "react-reconciler";
import { DefaultEventPriority, DiscreteEventPriority, NoEventPriority } from "react-reconciler/constants.js";

import { unsupported } from "./environment.js";

const native = globalThis.__native;
const nodes = new Map();
let changes = [];
let lastId = 0;
let committing = false;
let priority = NoEventPriority;

/** The props without functions and children, and the names of the functions. */
function describe(props) {
  const plain = {};
  const events = [];
  for (const name in props) {
    const value = props[name];
    if (name === "children" || name === "ref" || value === undefined) continue;
    if (typeof value === "function") events.push(name);
    else plain[name] = name === "style" ? flatten(value) : value;
  }
  return { ...plain, events };
}

export function flatten(style) {
  if (!style) return {};
  if (!Array.isArray(style)) return style;
  return Object.assign({}, ...style.map(flatten));
}

function create(type, props) {
  const node = { id: ++lastId, type, props, sent: JSON.stringify(describe(props)) };
  node.handle = handle(node);
  nodes.set(node.id, node);
  changes.push(`["set",${node.id},${JSON.stringify(type)},${node.sent}]`);
  return node;
}

/** What a plugin gets as the `ref` of an element. */
function handle({ id }) {
  return {
    id,
    focus: () => command(id, "focus"),
    blur: () => command(id, "blur"),
    clear: () => command(id, "setText", { text: "" }),
    scrollToEnd: () => command(id, "scrollToEnd"),
    scrollTo: (to, y) => command(id, "scrollTo", typeof to === "object" ? { x: to.x ?? 0, y: to.y ?? 0 } : { x: to ?? 0, y: y ?? 0 }),
    measureInWindow: () => unsupported("ref.measureInWindow"),
    measure: () => unsupported("ref.measure"),
  };
}

/** Tells an element to do something that is no property of it. */
export function command(id, name, input = {}) {
  changes.push(`["do",${id},${JSON.stringify(name)},${JSON.stringify(input)}]`);
  // During a commit it goes along with the rest.
  if (!committing) send();
}

function send() {
  if (!changes.length) return;
  const commit = `[${changes.join(",")}]`;
  changes = [];
  native.commit(commit);
}

function createText(text) {
  const node = { id: ++lastId, type: "#text" };
  changes.push(`["text",${node.id},${JSON.stringify(text)}]`);
  return node;
}

const append = (parent, child) => void changes.push(`["insert",${parent.id},${child.id},null]`);
const insert = (parent, child, before) => void changes.push(`["insert",${parent.id},${child.id},${before.id}]`);
const remove = (parent, child) => void changes.push(`["remove",${parent.id},${child.id}]`);
const hide = (node, hidden) => void changes.push(`["hide",${node.id},${hidden}]`);

const reconciler = Reconciler({
  rendererPackageName: "paseo-plugin-screens",
  rendererVersion: "0",
  extraDevToolsConfig: null,
  isPrimaryRenderer: true,
  supportsMutation: true,
  supportsPersistence: false,
  supportsHydration: false,
  supportsMicrotasks: true,
  scheduleMicrotask: queueMicrotask,
  scheduleTimeout: setTimeout,
  cancelTimeout: clearTimeout,
  noTimeout: -1,
  NotPendingTransition: null,
  HostTransitionContext: { $$typeof: Symbol.for("react.context"), _currentValue: null, _currentValue2: null },

  getRootHostContext: () => ({ insideText: false }),
  getChildHostContext: (parent, type) => {
    const insideText = type === "Text";
    return parent.insideText === insideText ? parent : { insideText };
  },
  getPublicInstance: (node) => node.handle,
  shouldSetTextContent: () => false,
  createInstance: create,
  createTextInstance(text, _root, context) {
    if (!context.insideText && text.trim()) {
      console.error(`Text strings must be rendered within a <Text> component: ${JSON.stringify(text.slice(0, 40))}`);
    }
    return createText(text);
  },
  appendInitialChild: append,
  finalizeInitialChildren: () => false,
  appendChild: append,
  appendChildToContainer: append,
  insertBefore: insert,
  insertInContainerBefore: insert,
  removeChild: remove,
  removeChildFromContainer: remove,
  clearContainer: (root) => void changes.push(`["clear",${root.id}]`),
  commitUpdate(node, _type, _before, props) {
    node.props = props;
    const sent = JSON.stringify(describe(props));
    if (sent === node.sent) return;
    node.sent = sent;
    changes.push(`["set",${node.id},${JSON.stringify(node.type)},${sent}]`);
  },
  commitTextUpdate: (node, _before, text) => void changes.push(`["text",${node.id},${JSON.stringify(text)}]`),
  hideInstance: (node) => hide(node, true),
  unhideInstance: (node) => hide(node, false),
  hideTextInstance: (node) => hide(node, true),
  unhideTextInstance: (node) => hide(node, false),
  detachDeletedInstance(node) {
    nodes.delete(node.id);
  },
  prepareForCommit() {
    committing = true;
    return null;
  },
  resetAfterCommit() {
    committing = false;
    send();
  },
  preparePortalMount() {},

  getCurrentUpdatePriority: () => priority,
  setCurrentUpdatePriority: (next) => void (priority = next),
  resolveUpdatePriority: () => priority || DefaultEventPriority,
  resolveEventType: () => null,
  resolveEventTimeStamp: () => -1.1,
  shouldAttemptEagerTransition: () => false,
  trackSchedulerEvent() {},
  requestPostPaintCallback() {},
  maySuspendCommit: () => false,
  maySuspendCommitOnUpdate: () => false,
  maySuspendCommitInSyncRender: () => false,
  preloadInstance: () => true,
  startSuspendingCommit: () => null,
  suspendInstance() {},
  waitForCommitToBeReady: () => null,
  resetFormInstance() {},
  getInstanceFromNode: () => null,
  getInstanceFromScope: () => null,
  beforeActiveInstanceBlur() {},
  afterActiveInstanceBlur() {},
  prepareScopeUpdate() {},
});

/** Draws `element` as all that a surface shows. Each surface is a tree of its own in the same engine. */
export function createRoot(surface, onError) {
  const root = { id: ++lastId };
  changes.push(`["root",${root.id},${JSON.stringify(surface)}]`);
  const report = (error, info) => onError(error, info?.componentStack);
  const container = reconciler.createContainer(root, 1, null, false, null, "", report, report, report, () => {}, null);
  return {
    render(element) {
      reconciler.updateContainerSync(element, container, null, null);
      reconciler.flushSyncWork();
    },
  };
}

/** A person did something. What it changes is ready when this returns. */
export function dispatch(id, name, event) {
  const handler = nodes.get(id)?.props[name];
  if (typeof handler !== "function") return;
  act(() => handler(event));
}

export function act(callback) {
  const before = priority;
  priority = DiscreteEventPriority;
  try {
    callback();
  } finally {
    priority = before;
    reconciler.flushSyncWork();
  }
}
