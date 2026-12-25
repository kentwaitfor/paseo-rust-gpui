// Stands behind the module name "react-native".

import { createElement, useMemo, useState } from "react";
import { unsupported } from "./environment.js";
import { flatten } from "./renderer.js";

const View = (props) => createElement("View", props);
const Text = (props) => createElement("Text", props);

function touch(event) {
  return {
    nativeEvent: event, timeStamp: performance.now(), defaultPrevented: false,
    preventDefault() {}, stopPropagation() {}, persist() {},
  };
}

function Pressable({ style, children, disabled, onPress, onPressIn, onPressOut, onHoverIn, onHoverOut, ...props }) {
  const [pressed, setPressed] = useState(false);
  const [hovered, setHovered] = useState(false);
  const state = { pressed, hovered, focused: false };
  // Without them a click needs no extra trips between the two sides.
  const showsPress = typeof style === "function" || typeof children === "function";
  const listeners = useMemo(() => {
    if (disabled) return {};
    return {
      onPress: (event) => onPress?.(touch(event)),
      ...((showsPress || onPressIn) && { onPressIn: (event) => (setPressed(true), onPressIn?.(touch(event))) }),
      ...((showsPress || onPressOut) && { onPressOut: (event) => (setPressed(false), onPressOut?.(touch(event))) }),
      ...((showsPress || onHoverIn) && { onHoverIn: (event) => (setHovered(true), onHoverIn?.(touch(event))) }),
      ...((showsPress || onHoverOut) && { onHoverOut: (event) => (setHovered(false), onHoverOut?.(touch(event))) }),
    };
  }, [disabled, showsPress, onPress, onPressIn, onPressOut, onHoverIn, onHoverOut]);
  return createElement("View", {
    ...props,
    ...listeners,
    pressable: true,
    disabled: !!disabled,
    style: typeof style === "function" ? style(state) : style,
    children: typeof children === "function" ? children(state) : children,
  });
}

const StyleSheet = {
  create: (styles) => styles,
  flatten,
  compose: (one, two) => (one && two ? [one, two] : (one ?? two)),
  hairlineWidth: 1,
  absoluteFill: { position: "absolute", top: 0, right: 0, bottom: 0, left: 0 },
};

const Platform = {
  OS: globalThis.__native.system,
  Version: 0,
  isPad: false,
  isTV: false,
  isTesting: false,
  constants: {},
  /** A plugin that knows no Linux or macOS most likely wants what it does on the web, where Paseo's desktop app runs. */
  select: (choices) => {
    for (const name of [globalThis.__native.system, "web", "native", "default"]) if (name in choices) return choices[name];
  },
};

const known = { View, Text, Pressable, StyleSheet, Platform };

/** Everything else says its name when a plugin takes it, and leaves a mark where it would be drawn. */
export function withGaps(module, names) {
  const stands = new Map();
  return new Proxy(names, {
    get(target, name) {
      if (typeof name !== "string" || name === "__esModule" || name in target) return target[name];
      unsupported(`${module}: ${name}`);
      if (!/^[A-Z]/.test(name)) return undefined;
      if (!stands.has(name)) stands.set(name, () => createElement("Missing", { name }));
      return stands.get(name);
    },
  });
}

export const reactNative = withGaps("react-native", known);
