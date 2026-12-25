// A plugin that only measures. It is written as Paseo's daemon hands a bundle to the app.
(function (require) {
  const module = { exports: {} };
  const { useState } = require("react");
  const { jsx, jsxs } = require("react/jsx-runtime");
  const { Pressable, Text, TextInput, View } = require("react-native");
  const { useToast } = require("@getpaseo/plugin/client/ui");

  const button = { borderWidth: 1, borderColor: "#888888", borderRadius: 8, padding: 10 };
  const Button = ({ label, onPress }) =>
    jsx(Pressable, { accessibilityLabel: label, onPress, style: button, children: jsx(Text, { style: { color: "white" }, children: label }) });

  function Counter() {
    const [count, setCount] = useState(0);
    return jsxs(View, { children: [
      jsx(Button, { label: "Count", onPress: () => setCount(count + 1) }),
      jsx(Text, { style: { color: "white" }, children: `Counted ${count}` }),
    ] });
  }

  /** What is in the field is always what `change` made of it. */
  function Field({ label, change }) {
    const [text, setText] = useState("");
    return jsxs(View, { children: [
      jsx(TextInput, {
        accessibilityLabel: label, value: text, onChangeText: (next) => setText(change(next)),
        style: { color: "white", borderWidth: 1, borderColor: "#888888", padding: 8 },
      }),
      jsx(Text, { style: { color: "white" }, children: `${label}: ${text}` }),
    ] });
  }

  const wait = (time) => {
    for (const end = Date.now() + time; Date.now() < end; );
  };
  function Endless() {
    const [loops, setLoops] = useState(false);
    // It also swallows whatever would stop it.
    while (loops) try { for (;;); } catch {}
    return jsx(Button, { label: "Loop in a render", onPress: () => setLoops(true) });
  }

  const held = [];
  module.exports.default = (client) => {
    client.addScreen({ id: "main", title: "Probe", Component: () => {
      const toast = useToast();
      return jsxs(View, { style: { padding: 16, gap: 8 }, children: [
        jsx(Counter, {}),
        jsx(Field, { label: "Plain", change: (text) => text }),
        jsx(Field, { label: "Capitals", change: (text) => text.toUpperCase() }),
        jsx(Field, { label: "Digits", change: (text) => text.replace(/\D/g, "") }),
        jsx(Field, { label: "Busy", change: (text) => (wait(30), text) }),
        jsx(Button, { label: "Loop in a click", onPress() { for (;;) try { for (;;); } catch {} } }),
        jsx(Endless, {}),
        jsx(Button, { label: "Loop of promises", onPress() { const next = () => void Promise.resolve().then(next); next(); } }),
        jsx(Button, { label: "Slow pattern", onPress() { /^(a+)+$/.test(`${"a".repeat(40)}b`); } }),
        jsx(Button, { label: "Fill the memory", onPress() { for (;;) held.push(new Array(10_000).fill(held.length)); } }),
        jsx(Button, { label: "Fill the memory and hide it", onPress() { try { for (;;) held.push("x".repeat(100_000) + held.length); } catch { toast.show("Still here"); } } }),
        jsx(Button, { label: "Never rest", onPress() { setInterval(() => wait(5), 0); } }),
      ] });
    } });
    return () => {};
  };
  return module.exports;
})
