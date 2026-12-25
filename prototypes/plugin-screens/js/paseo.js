// Paseo's own components for plugins: as many as the plugins here use, built from the ones of React Native. Their sizes
// and colors are those of Paseo 0.22.4 in a wide window.

import { createContext, useContext, useMemo, useState } from "react";
import { FlatList, h, Pressable, ScrollView, Text, TextInput, View } from "./react-native.js";

const native = globalThis.__native;

/** Colors and wishes to the app that surround each thing a plugin adds. */
export const Surroundings = createContext(null);
const useSurroundings = () => useContext(Surroundings);

function Icon({ name, size = 16, color, strokeWidth = 1.5 }) {
  const { colors } = useSurroundings();
  if (!native.hasIcon(name)) throw new Error(`Icon has an unknown icon: ${name}`);
  return h("Icon", { name, size, strokeWidth, color: color ?? colors.foregroundMuted });
}

/** What a plugin gives as an icon: a name, or a component of its own. */
const draw = (icon, props) => (typeof icon === "string" ? h(Icon, { name: icon, ...props }) : h(icon, props));

const Dialog = createContext(null);

function Modal({ title, icon, open, onOpenChange, children }) {
  const dialog = useMemo(() => ({ title, icon, open, close: () => onOpenChange(false) }), [title, icon, open, onOpenChange]);
  return h(Dialog.Provider, { value: dialog }, children);
}

Modal.Content = function ModalContent({ children, style, contentContainerStyle, scrollable = true }) {
  const dialog = useContext(Dialog);
  const { colors } = useSurroundings();
  if (!dialog) throw new Error("Modal.Content must be rendered inside Modal");
  if (!dialog.open) return null;
  const fixed = { flex: 1, minHeight: 0 };
  const content = h(View, { style: [{ padding: 24, gap: 16 }, scrollable ? { flexGrow: 1 } : fixed, contentContainerStyle] }, children);
  return h("Overlay", { onDismiss: dialog.close },
    h("View", { style: { flex: 1, padding: 24, alignItems: "center", justifyContent: "center", backgroundColor: "rgba(0,0,0,0.55)" }, onPress: dialog.close },
      h("View", {
        // A press in the dialog is not one beside it.
        blocks: true,
        style: {
          width: "100%", maxWidth: 520, maxHeight: "85%", height: scrollable ? undefined : "85%", flexShrink: 1, overflow: "hidden",
          backgroundColor: colors.surface0, borderRadius: 12, borderWidth: 1, borderColor: colors.borderAccent,
        },
      },
        h(View, { style: { borderBottomWidth: 1, borderColor: colors.border } },
          h(View, { style: { minHeight: 64, paddingHorizontal: 24, paddingVertical: 16, flexDirection: "row", alignItems: "center", gap: 8 } },
            dialog.icon,
            h(Text, { style: { flex: 1, color: colors.foreground, fontWeight: "500" }, numberOfLines: 1 }, dialog.title),
            h(IconButton, { icon: "X", label: "Close", onPress: dialog.close, style: { marginVertical: -5, marginRight: -5 } }))),
        // GPUI cuts off what is inside at straight edges, also where the corners are round.
        h(View, { style: [{ borderBottomLeftRadius: 11, borderBottomRightRadius: 11 }, scrollable ? { flexGrow: 1, flexShrink: 1, minHeight: 0 } : fixed, style] },
          scrollable ? h(ScrollView, { style: { flexGrow: 0 }, contentContainerStyle: { flexGrow: 1 } }, content) : content))));
};

function IconButton({ icon, label, onPress, style }) {
  const { colors } = useSurroundings();
  return h(Pressable, {
    accessibilityRole: "button", accessibilityLabel: label, tooltip: label, onPress,
    style: ({ hovered }) => [
      { width: 26, height: 26, borderRadius: 13, alignItems: "center", justifyContent: "center", backgroundColor: hovered ? colors.surface2 : undefined }, style,
    ],
  }, ({ hovered }) => h(Icon, { name: icon, size: 16, color: hovered ? colors.foreground : colors.foregroundMuted }));
}

/** Where a control in a composer runs what a plugin does. It waits for a promise and shows an error. */
function usePending() {
  const { toast } = useSurroundings();
  const [pending, setPending] = useState(false);
  const run = (act) => {
    const fail = (error) => toast.error(error instanceof Error ? error.message : String(error));
    try {
      const result = act();
      if (!result) return;
      setPending(true);
      result.catch(fail).finally(() => setPending(false));
    } catch (error) {
      fail(error);
    }
  };
  return [pending, run];
}

function ComposerButton({ icon, title, label, caret, highlight, disabled, open, onPress, children }) {
  const { colors } = useSurroundings();
  return h(Pressable, {
    accessibilityRole: "button", accessibilityLabel: title, tooltip: open ? undefined : title, tooltipAtOnce: true, disabled, onPress,
    style: ({ hovered, pressed }) => [
      { height: 28, borderRadius: 14, flexDirection: "row", alignItems: "center", gap: 4 },
      label ? { paddingHorizontal: 8, flexShrink: 1 } : { width: 28, justifyContent: "center" },
      hovered && { backgroundColor: colors.surface2 },
      (pressed || open) && { backgroundColor: colors.surface2 },
      disabled && { opacity: 0.5 },
    ],
  },
    draw(icon, { size: 16, color: highlight ?? colors.foregroundMuted }),
    label && h(Text, { style: { color: colors.foregroundMuted, flexShrink: 1 }, numberOfLines: 1 }, label),
    caret && h(View, { style: { top: 1 } }, h(Icon, { name: "ChevronDown", size: 14 })),
    children);
}

function Toggle({ title, icon, disabled, value, onValueChange }) {
  const { colors } = useSurroundings();
  const [pending, run] = usePending();
  return h(ComposerButton, {
    icon, title, disabled: disabled || pending, highlight: value ? colors.blue : undefined, onPress: () => run(() => onValueChange({ value: !value })),
  });
}

function Action({ title, icon, disabled, onPress }) {
  const [pending, run] = usePending();
  return h(ComposerButton, { icon, title, disabled: disabled || pending, onPress: () => run(() => onPress({})) });
}

function Select({ title, icon, disabled, value, options, onValueChange }) {
  const [pending, run] = usePending();
  const [open, setOpen] = useState(false);
  const label = options.find((option) => option.value === value)?.label ?? title;
  const pick = (value) => (setOpen(false), run(() => onValueChange({ value })));
  return h(ComposerButton, { icon, title, label, caret: true, open, disabled: disabled || pending, onPress: () => setOpen(!open) },
    open && h(Menu, { options, value, pick, close: () => setOpen(false) }));
}

function Menu({ options, value, pick, close }) {
  const { colors } = useSurroundings();
  const [search, setSearch] = useState("");
  const [moved, setMoved] = useState(null);
  const term = search.trim().toLowerCase();
  const found = options.filter(({ label, description }) => !term || `${label} ${description ?? ""}`.toLowerCase().includes(term));
  const at = moved ?? Math.max(0, found.findIndex((option) => option.value === value));
  const key = ({ nativeEvent: { key } }) => {
    if (key === "enter" && found[at]) pick(found[at].value);
    else if (key === "escape") close();
    else if (key === "down" || key === "up") setMoved((at + (key === "down" ? 1 : found.length - 1)) % Math.max(1, found.length));
  };
  return h("Floating", { onDismiss: close, distance: 5 },
    h(View, {
      style: { backgroundColor: colors.surface0, borderRadius: 8, borderWidth: 1, borderColor: colors.borderAccent, maxHeight: 400, maxWidth: 400, minWidth: 200, overflow: "hidden" }, shadow: true,
    },
      h(View, { style: { flexDirection: "row", alignItems: "center", paddingHorizontal: 12, gap: 8, backgroundColor: colors.surface1, borderBottomWidth: 1, borderColor: colors.border } },
        h(Icon, { name: "Search", size: 16 }),
        h(TextInput, {
          autoFocus: true, placeholder: "Search...", placeholderTextColor: colors.foregroundMuted, value: search, onKeyPress: key, keys: ["up", "down", "enter", "escape"],
          onChangeText: (text) => (setSearch(text), setMoved(0)), style: { outlineWidth: 0, flex: 1, height: 40, paddingVertical: 12, color: colors.foreground },
        })),
      h(ScrollView, { style: { flexGrow: 0 }, contentContainerStyle: { paddingVertical: 4 } },
        found.length === 0 && h(Text, { style: { paddingHorizontal: 12, paddingVertical: 8, color: colors.foregroundMuted } }, "No options match your search."),
        found.map((option, index) =>
          h(Pressable, {
            key: option.value, accessibilityLabel: option.label, onPress: () => pick(option.value), onHoverIn: () => setMoved(index),
            style: { flexDirection: "row", alignItems: "center", minHeight: 36, gap: 8, paddingHorizontal: 12, paddingVertical: 8, backgroundColor: index === at ? colors.surface2 : undefined },
          },
            h(View, { style: { flexGrow: 1, flexShrink: 1, flexDirection: "row", alignItems: "baseline", gap: 8 } },
              h(Text, { style: { color: colors.foreground } }, option.label),
              option.description && h(Text, { style: { fontSize: 12, color: colors.foregroundMuted, flexShrink: 1 }, numberOfLines: 1 }, option.description)),
            option.value === value && h(Icon, { name: "Check", size: 16 }))))));
}

/** A button above the composer. The plugin only describes it, and Paseo draws it. */
export function ComposerPill({ item: { button }, content }) {
  const { colors } = useSurroundings();
  const [pending, run] = usePending();
  const [open, setOpen] = useState(false);
  const { kind, onPress, Content } = button.behavior;
  if (kind === "menu") throw new Error("The prototype draws no menus of pills");
  const close = () => setOpen(false);
  const raised = kind === "popover" ? () => setOpen(!open) : () => run(onPress);
  return h(View, null,
    h(Pressable, {
      accessibilityRole: "button", accessibilityLabel: button.title, tooltip: open ? undefined : button.title, disabled: button.disabled || pending, onPress: raised,
      style: ({ hovered }) => ({
        flexDirection: "row", alignItems: "center", gap: 8, minHeight: 32, paddingHorizontal: 12, paddingVertical: 4, borderRadius: 16, borderWidth: 1,
        borderColor: colors.borderAccent, backgroundColor: hovered || open ? colors.surface2 : colors.surface1, opacity: button.disabled ? 0.5 : 1,
      }),
    },
      h(View, { style: { width: 16, height: 16, alignItems: "center", justifyContent: "center" } }, draw(button.icon, { ...content, size: 14, color: colors.foregroundMuted })),
      h(Text, { style: { fontSize: 12, color: colors.foregroundMuted }, numberOfLines: 1 }, button.label),
      kind === "popover" && h(Icon, { name: "ChevronUp", size: 14 })),
    open && h("Floating", { onDismiss: close, distance: 12 },
      h(View, {
        style: { backgroundColor: colors.surface1, borderRadius: 8, borderWidth: 1, borderColor: colors.borderAccent, minWidth: 280, maxWidth: 420, maxHeight: 440, overflow: "hidden" }, shadow: true,
      }, h(ScrollView, { style: { flexGrow: 0 } }, h(Content, { ...content, close })))));
}

function SidebarRow({ icon, label, onPress, active, trailing }) {
  const { colors, title } = useSurroundings();
  return h(View, { style: { paddingHorizontal: 8 } },
    h(Pressable, {
      accessibilityRole: "button", onPress,
      style: ({ hovered }) => ({
        minHeight: 28, borderRadius: 8, flexDirection: "row", alignItems: "center", gap: 8, paddingHorizontal: 8, paddingVertical: 4,
        backgroundColor: active || hovered ? colors.surfaceSidebarHover : undefined,
      }),
    }, ({ hovered }) => [
      icon && h(View, { key: "icon" }, draw(icon, { size: 16, color: active || hovered ? colors.foreground : colors.foregroundMuted })),
      h(Text, { key: "label", numberOfLines: 1, style: { flexShrink: 1, color: active || hovered ? colors.foreground : colors.foregroundMuted } }, label ?? title),
      trailing,
    ]));
}

const useToast = () => useSurroundings().toast;

export const components = (call) => ({
  Modal, ScrollView, FlatList, TextInput, Icon, Select, Toggle, Action, SidebarRow, useToast,
  copyText: (text) => call("copyText", { text: String(text) }),
});
