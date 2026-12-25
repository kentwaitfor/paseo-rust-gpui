// Stands behind the module name "react-native".

import { createElement, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useReducer, useRef, useState } from "react";
import { unsupported } from "./environment.js";
import { command, flatten } from "./renderer.js";

export const h = createElement;

const View = (props) => h("View", props);
const Text = (props) => h("Text", props);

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
  return h("View", {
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

const SCROLLS = { flexGrow: 1, flexShrink: 1 };

/** Rust scrolls. JavaScript hears where it is, if it asks. */
function ScrollView({
  ref, horizontal, style, contentContainerStyle, children, onScroll, onContentSizeChange,
  // Only for fingers and the keyboard of a phone, or how the system draws it.
  scrollEventThrottle, keyboardShouldPersistTaps, keyboardDismissMode, showsVerticalScrollIndicator, showsHorizontalScrollIndicator,
  bounces, nestedScrollEnabled, alwaysBounceVertical, directionalLockEnabled, ...props
}) {
  const direction = { flexDirection: horizontal ? "row" : "column" };
  return h("Scroll", {
    ...props,
    ref,
    horizontal: !!horizontal,
    style: [SCROLLS, direction, style],
    onScroll: onScroll && ((event) => onScroll(touch(event))),
    onContentSizeChange: onContentSizeChange && (({ width, height }) => onContentSizeChange(width, height)),
    children: h("View", { style: [direction, contentContainerStyle], children }),
  });
}

/** Rows this far beyond what is seen are drawn too, in heights of the view. */
const BEYOND = 1;

const FIRST_ROWS = 10;

/** With `getItemLayout` it only makes the rows that are close. Without it, all of them, some at a time. */
function FlatList({
  ref, data, renderItem, keyExtractor, getItemLayout, initialNumToRender = FIRST_ROWS, horizontal, extraData, numColumns = 1,
  ListHeaderComponent, ListFooterComponent, ListEmptyComponent, ItemSeparatorComponent,
  onScroll, onLayout, onEndReached, onEndReachedThreshold = 0.5, windowSize, maxToRenderPerBatch, removeClippedSubviews, ...props
}) {
  if (numColumns !== 1) unsupported("FlatList: numColumns");
  const scroll = useRef(null);
  const rows = data ?? [];
  const [seen, setSeen] = useState({ from: 0, size: 0 });
  const [made, setMade] = useState(initialNumToRender);
  const reached = useRef(-1);
  const along = (point) => (horizontal ? point.x : point.y);
  const size = (box) => (horizontal ? box.width : box.height);

  useImperativeHandle(ref, () => ({
    scrollToEnd: () => scroll.current?.scrollToEnd(),
    scrollToOffset: ({ offset }) => scroll.current?.scrollTo(horizontal ? { x: offset } : { y: offset }),
    scrollToIndex: ({ index }) => {
      if (!getItemLayout) return unsupported("FlatList: scrollToIndex without getItemLayout");
      const { offset } = getItemLayout(data, index);
      scroll.current?.scrollTo(horizontal ? { x: offset } : { y: offset });
    },
  }), [data, getItemLayout, horizontal]);

  useEffect(() => {
    if (getItemLayout || made >= rows.length) return;
    const next = setTimeout(() => setMade(made + FIRST_ROWS), 0);
    return () => clearTimeout(next);
  }, [getItemLayout, made, rows.length]);

  let [first, last] = [0, Math.min(made, rows.length)];
  let [before, after] = [0, 0];
  if (getItemLayout && rows.length) {
    const [top, bottom] = [seen.from - seen.size * BEYOND, seen.from + seen.size * (1 + BEYOND)];
    const start = (index) => getItemLayout(data, index).offset;
    const end = (index) => start(index) + getItemLayout(data, index).length;
    first = lowest(rows.length - 1, (index) => end(index) >= top);
    last = Math.max(lowest(rows.length, (index) => start(index) > bottom), Math.min(initialNumToRender, rows.length));
    before = start(first);
    after = end(rows.length - 1) - end(last - 1);
  }
  const part = (what) => (what ? (typeof what === "function" ? h(what) : what) : null);
  const space = (length) => (length > 0 ? h("View", { style: horizontal ? { width: length } : { height: length } }) : null);
  return h(ScrollView, {
    ...props,
    ref: scroll,
    horizontal,
    onLayout: (event) => (setSeen((seen) => ({ ...seen, size: size(event.nativeEvent.layout) })), onLayout?.(event)),
    onScroll: (event) => {
      const { contentOffset, contentSize, layoutMeasurement } = event.nativeEvent;
      const from = along(contentOffset);
      // A new window every half a view is enough.
      setSeen((seen) => (Math.abs(seen.from - from) > (seen.size * BEYOND) / 2 ? { ...seen, from } : seen));
      const left = size(contentSize) - size(layoutMeasurement) - from;
      if (left < size(layoutMeasurement) * onEndReachedThreshold && reached.current !== rows.length) {
        reached.current = rows.length;
        onEndReached?.({ distanceFromEnd: left });
      }
      onScroll?.(event);
    },
    children: [
      h("View", { key: "header", children: part(ListHeaderComponent) }),
      rows.length ? null : h("View", { key: "empty", children: part(ListEmptyComponent) }),
      h("View", { key: "before", children: space(before) }),
      ...rows.slice(first, last).map((item, at) => {
        const index = first + at;
        const key = keyExtractor ? keyExtractor(item, index) : (item?.key ?? item?.id ?? String(index));
        return h("View", { key: `row ${key}` },
          renderItem({ item, index, separators: {} }),
          ItemSeparatorComponent && index < rows.length - 1 ? h(ItemSeparatorComponent) : null);
      }),
      h("View", { key: "after", children: space(after) }),
      h("View", { key: "footer", children: part(ListFooterComponent) }),
    ],
  });
}

/** The lowest index up to `end` for which `is` holds. It holds for all after it. */
function lowest(end, is) {
  let start = 0;
  while (start < end) {
    const middle = (start + end) >> 1;
    if (is(middle)) end = middle;
    else start = middle + 1;
  }
  return start;
}

/**
 * Rust owns the text, so typing never waits for JavaScript. Each edit has a number. When the plugin wants another text,
 * it says which edit it had seen, and Rust leaves the text alone if there was one after that. Then the plugin hears of
 * that one too, and says again what it wants. React Native does the same.
 */
function TextInput({
  ref, value, defaultValue, onChangeText, onChange, onSubmitEditing, onFocus, onBlur, onKeyPress, onEndEditing, multiline, editable = true,
  secureTextEntry, readOnly,
  // Of the keyboard of a phone, or of how a browser fills it in.
  autoCorrect, autoCapitalize, autoComplete, spellCheck, keyboardType, inputMode, returnKeyType, enterKeyHint, textContentType, blurOnSubmit,
  keyboardAppearance, underlineColorAndroid, clearButtonMode, ...props
}) {
  const field = useRef(null);
  const seen = useRef({ text: value ?? defaultValue ?? "", count: 0 });
  const [, look] = useReducer((edits) => edits + 1, 0);
  useImperativeHandle(ref, () => ({ ...field.current, isFocused: () => !!seen.current.focused, value: seen.current.text }), []);
  useLayoutEffect(() => {
    if (value === undefined || value === null || value === seen.current.text) return;
    seen.current.text = value;
    command(field.current.id, "setText", { text: value, count: seen.current.count });
  });
  return h("Input", {
    ...props,
    ref: field,
    initialText: seen.current.count ? undefined : seen.current.text,
    multiline: !!multiline,
    secret: !!secureTextEntry,
    disabled: !editable || !!readOnly,
    onEdit: ({ text, count }) => {
      Object.assign(seen.current, { text, count });
      // Also when the plugin does not change anything, its text has to win.
      look();
      onChange?.(touch({ text, eventCount: count }));
      onChangeText?.(text);
    },
    onReturn: () => {
      onSubmitEditing?.(touch({ text: seen.current.text }));
      onEndEditing?.(touch({ text: seen.current.text }));
    },
    onFocus: () => ((seen.current.focused = true), onFocus?.(touch({}))),
    onBlur: () => ((seen.current.focused = false), onBlur?.(touch({}))),
    ...(onKeyPress && { onKey: (event) => onKeyPress(touch(event)) }),
  });
}

const ActivityIndicator = ({ size = "small", color = "#1976D2", animating = true, style }) =>
  h("View", { style: [{ alignItems: "center", justifyContent: "center" }, style] },
    animating ? h("Spinner", { size: size === "large" ? 36 : size === "small" ? 20 : size, color }) : null);

const known = { View, Text, Pressable, StyleSheet, Platform, ScrollView, FlatList, TextInput, ActivityIndicator };

/** Everything else says its name when a plugin takes it, and leaves a mark where it would be drawn. */
export function withGaps(module, names) {
  const stands = new Map();
  return new Proxy(names, {
    get(target, name) {
      if (typeof name !== "string" || name === "__esModule" || name in target) return target[name];
      unsupported(`${module}: ${name}`);
      if (!/^[A-Z]/.test(name)) return undefined;
      if (!stands.has(name)) stands.set(name, () => h("Missing", { name }));
      return stands.get(name);
    },
  });
}

export const reactNative = withGaps("react-native", known);
export { View, Text, Pressable, ScrollView, FlatList, TextInput, useCallback };
