// Random output of programs, the same for the same seed.

const CSI = "\x1b[";

/** Numbers from 0 to below `end`. */
export function random(seed) {
  let state = seed | 0;
  return (end) => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) % end;
  };
}

const SENTENCE = "The quick brown fox jumps over the lazy dog. ";

// Marks alone, joiners, flags, Hangul parts, Indian scripts, a prefix, soft hyphen, ambiguous widths.
const ODD_CHARACTERS = [
  0x301, 0x20dd, 0x200d, 0x200b, 0xfe0f, 0xfe0e, 0x1f1e9, 0x1f1ea, 0x1100, 0x1161, 0x11a8, 0xac00, 0xac01, 0x915, 0x94d,
  0x937, 0x93e, 0x93f, 0xe33, 0x600, 0xad, 0x2764, 0x1f469, 0x1f3fd, 0x1f4bb, 0xa1, 0xa9, 0x4e2d, 0x1fae9, 0x61, 0x31,
];

/** Each kind of output, given a random number and the size of the terminal. */
export const KINDS = {
  text: (below) => "abcdefghij klmnop qrstu".slice(0, 1 + below(22)),
  long: (below, columns) => SENTENCE.repeat(3).slice(0, below(3 * columns)),
  wide: (below) => pick(below, ["中文", "日本語テスト", "👋🏽", "é", "e\u0301", "👨‍👩‍👧", "🇩🇪", "❤️", "한국어", "😀"]),
  /** Characters whose width and joining are special. */
  odd: (below) =>
    Array.from({ length: 1 + below(5) }, () => String.fromCodePoint(pick(below, ODD_CHARACTERS))).join(""),
  newline: (below) => pick(below, ["\r\n", "\r\n", "\n", "\r", "\r\n\r\n\r\n"]),
  control: (below) => pick(below, ["\b", "\t", "\x1bM", "\x1bD", "\x1bE", "\x1bH", "\x84", "\x85", "\x88", `${CSI}g`, `${CSI}Z`, `${CSI}I`]),
  move: (below, columns, rows) =>
    CSI +
    pick(below, [
      `${1 + below(rows)};${1 + below(columns)}H`,
      "H",
      `${below(6)}A`,
      `${below(6)}B`,
      `${below(20)}C`,
      `${below(20)}D`,
      `${1 + below(columns)}G`,
      `${1 + below(rows)}d`,
      `${below(4)}E`,
      `${below(4)}F`,
    ]),
  style: (below) =>
    `${CSI}${pick(below, "0,,1,2,3,4,5,7,8,9,21,22,24,27,31,42,39,49,53,55,94,103,38;5;200,38;5;1,48;5;20,48;5;2,38;2;1;2;3,48;2;9;8;7,4:3,1;2;33;44".split(","))}m`,
  erase: (below) => CSI + pick(below, ["J", "1J", "2J", `H${CSI}2J`, `H${CSI}2J${CSI}3J`, "3J", "K", "1K", "2K", `${below(9)}X`]),
  edit: (below) => `${CSI}${below(5)}${pick(below, ["L", "M", "@", "P", "S", "T", "b"])}`,
  margins: (below, _, rows) => pick(below, [`${CSI}r`, `${CSI}${1 + below(rows)};${1 + below(rows)}r`]),
  cursor: (below) => pick(below, ["\x1b7", "\x1b8", `${CSI}s`, `${CSI}u`]),
  mode: (below) =>
    CSI +
    pick(below, "?6h,?6l,?7l,?7h,4h,4l,20h,20l,?25l,?25h,?1h,?2004h,?1000h,?1002h,?1003l,?1006h,?1016h,?45h,?1004h,?66h,3 q,0 q".split(",")),
  alternate: (below) => `${CSI}?${pick(below, ["1049", "47", "1047", "1048"])}${pick(below, ["h", "l"])}`,
  link: (below) => pick(below, ["\x1b]8;;https://example.com\x07link", "\x1b]8;;\x07"]),
  charset: (below) => pick(below, ["\x1b(0", "\x1b(B", "\x0e", "\x0f", "\x1b)0"]),
  reset: (below) => pick(below, ["\x1bc", `${CSI}!p`]),
  resize: (below) => size(below),
};

function pick(below, list) {
  return list[below(list.length)];
}

const size = (below) => [10 + below(30), 4 + below(10)];

/** One terminal of a random size with up to 33 steps of these kinds. */
export function randomCase(below, kinds) {
  let [columns, rows] = size(below);
  const made = { columns, rows, history: pick(below, [10000, 10000, 20]), steps: [] };
  for (let left = 3 + below(30); left > 0; left -= 1) {
    const step = KINDS[pick(below, kinds)](below, columns, rows);
    if (typeof step !== "string") [columns, rows] = step;
    made.steps.push(step);
  }
  return made;
}

/** Kinds that go together. The first ones are mostly the same in both, the others show what differs. */
export const GROUPS = {
  writing: ["text", "long", "newline", "move", "erase", "style"],
  editing: ["text", "long", "newline", "edit", "margins", "move"],
  wide: ["text", "wide", "newline", "move", "edit"],
  odd: ["odd", "odd", "text", "wide", "newline", "move", "mode", "edit", "style"],
  wideResized: ["text", "long", "wide", "newline", "resize"],
  resized: ["text", "long", "newline", "style", "erase", "resize"],
  alternate: ["text", "long", "newline", "alternate", "cursor", "mode", "erase"],
  controls: ["text", "long", "newline", "control", "charset", "link", "reset", "mode"],
  colors: ["text", "newline", "style", "erase", "edit", "margins", "alternate"],
  tabs: ["text", "newline", "control", "alternate", "resize", "reset"],
  everything: Object.keys(KINDS),
};
