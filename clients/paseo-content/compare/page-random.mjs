// Random changes of files, and what somebody does with the page that shows them.

const IN_LINES = [
  "let", "value", "total_1", "f(a, b)", "=>", "==", "===", "!=", "->", "::", "++", "--", "=", "+", ";", " ", " ", "  ", "\t", "\t\t", "{", "}", "0", "42",
  "é", "e\u0301", "日本", "😀", "👨‍👩‍👧‍👦", "👍🏽", "🇯🇵", "🇯🇵🇫🇷", "🇯", "\u200d", "لام", "سلام", "कः", "가", "\r", "\u00a0", "\"a b\"", "// why", "_", "x".repeat(40),
];

export function randomPage(random) {
  const pick = (list) => list[random(list.length)];
  const line = () => Array.from({ length: random(random(6) ? 9 : 60) }, () => pick(IN_LINES)).join("").toWellFormed();
  const hunk = () => {
    const lines = Array.from({ length: random(random(5) ? 14 : 80) }, () => [pick(["add", "remove", "context"]), line()]);
    if (random(8)) lines.unshift(["header", pick(["@@ -1,2 +1,3 @@", "@@ -10 +12 @@ fn main() {"])]);
    if (!random(20)) lines.splice(random(lines.length + 1), 0, ["header", "@@ later @@"]);
    return [pick([0, 1, 7, 95, 1200]), lines.length, pick([0, 1, 8, 99, 40_000]), lines.length, lines];
  };
  const file = (_, at) => [
    `${pick(["", "src/", "a/b/c/"])}${at}.rs`,
    pick([0, 0, 0, 0, 0, "binary", "too_large"]) || Array.from({ length: random(4) }, hunk),
  ];
  const width = () => pick([90, 120, 180, 333.5, 600, 1000]);
  const action = () => {
    const place = () => [random(1200), random(2000)];
    switch (random(12)) {
      case 0:
        return ["toggle", random(6)];
      case 1:
        return ["arrange"];
      case 2:
        return ["wrap"];
      case 3:
        return ["width", width()];
      case 4:
        return ["size", pick([10, 12, 13, 16])];
      case 5:
        return ["leave out", random(6)];
      case 6:
        return ["all", random(2) ? place() : null];
      case 7:
      case 8:
        return ["select", pick(["letter", "word", "line"]), place(), place(), random(60)];
      default:
        return ["scroll", random(1001) / 1000];
    }
  };
  return {
    files: Array.from({ length: random(5) }, file),
    split: !random(2),
    wraps: !random(2),
    width: width(),
    size: 12,
    view: pick([40, 100, 300, 800]),
    actions: Array.from({ length: 1 + random(9) }, action),
  };
}
