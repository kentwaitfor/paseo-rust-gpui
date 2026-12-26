// Random texts, and random keys that make sense together.

export const split = (keys) => keys.match(/<(?:[CSAM]-)*(?:\w+|[^>\s])>|<(?:wait|paste|select)-[^>]*>|[^]/gu) ?? [];

const LINES = [
  "", "", "one two three", "  let value = call(first, [second], {third: 4});", "\tindented by a tab", "foo.bar_baz(qux)", "a",
  "if (a && (b || c)) {", "  return 'it\\'s \"here\"';", "}", "Ends here. Starts there! Does it? Yes.", "x = -7 + 0x1f + 010 - 99",
  "word  word   word", "    ", "é日 ok", "<div class=\"a\">text</div>", "one one one", "foo-bar, foo/bar; foo",
  "a very long line that goes on and on until it is much wider than the window of the editor is, so that it has to scroll",
];
const LETTERS = [..."aeotfwi.,(x ="];
const WORDS = ["foo", "one", "o", "word", "zz", "e\\b", "[a-c]", "^", "$", "\\w+", "a|b", "(", "t.*e", "one two", "\\d", "."];

export function randomCase(seed) {
  let state = Math.imul(seed, 2654435761) >>> 0;
  const random = (below) => {
    state = (state + 0x6d2b79f5) | 0;
    let value = Math.imul(state ^ (state >>> 15), 1 | state);
    value = (value + Math.imul(value ^ (value >>> 7), 61 | value)) ^ value;
    return Math.floor((((value ^ (value >>> 14)) >>> 0) / 2 ** 32) * below);
  };
  const pick = (list) => list[random(list.length)];
  const times = () => (random(4) === 0 ? String(1 + random(random(3) === 0 ? 14 : 4)) : "");
  const letter = () => pick(LETTERS);
  const register = () => (random(6) === 0 ? `"${pick([..."abAB_-+1.:/0\""])}` : "");
  const motion = () =>
    times() +
    pick([
      ..."hjklhjklwbeWBE0^$|{}()%HMLGnN*#;,+-_",
      "gg", "ge", "gE", "gj", "gk", "g0", "g$", "g^", "gM", "g_", "[[", "]]", "[]", "][", "[(", "](", "])", "[{", "]}", "['", "]'", "[`",
      "]`", "<CR>", "<Left>", "<Right>", "<Up>", "<Down>", "<Home>", "<End>", "<Space>", "<BS>", "<C-n>", "<C-p>",
      `f${letter()}`, `F${letter()}`, `t${letter()}`, `T${letter()}`, "'a", "`a", "'b", "''", "``", "'.", "`<lt>", "'>",
      "<C-f>", "<C-b>", "<C-d>", "<C-u>", "[m", "]m", "g*", "g#",
    ]);
  const object = () => pick([..."ia"]) + pick([..."wWsp()b{}B[]<>t'\"`"]);
  const typed = () => {
    let keys = "";
    for (let left = random(6); left > 0; left -= 1) {
      keys += pick([
        ..."abc 1(", ..."xyz", "<CR>", "<BS>", "<Del>", "<Left>", "<C-w>", "<C-u>", "<C-t>", "<C-d>", "<C-n>", "<C-p>", "<Tab>", "é",
        "<C-r>a", "<C-r>\"", "<C-o>w", "<C-o>x", "<Up>", "<Home>", "<C-h>",
      ]);
    }
    return keys + pick(["<Esc>", "<Esc>", "<Esc>", "<Esc>", "<Esc>", "<Esc>", "<Esc>", "<Esc>", "<C-c>", "<C-[>", ""]);
  };
  const insert = () => times() + pick([..."iaIAoOsSCRR", "gi", "gI", "<Ins>"]) + typed();
  const range = () => pick(["", "", "%", ".", "$", "1", "2,3", "1,$", ".,+1", ".-1,.", "'a", "'<lt>,'>", "3", "0", "-1", "+", "2,"]);
  const search = () => pick(["/", "?"]) + pick(WORDS) + pick(["", "/e", "/i", "<BS>"]) + pick(["<CR>", "<CR>", "<CR>", "<Esc>", "<C-u>x<CR>", "<Up><CR>"]);
  const ex = () => {
    const at = range();
    const sign = pick(["/", "/", "/", "#"]);
    const what = pick([
      `s${sign}${pick(WORDS)}${sign}${pick(["X", "", "[&]", "$&$&", "\\n", "\\1", "$1", "a b", "\\t"])}${pick(["", `${sign}`, `${sign}g`, `${sign}gi`, `${sign}i`])}`,
      `s/${pick(WORDS)}/Y/gc<CR>${pick(["y", "n", "a", "q", "l", "yyy", "nyn", "<Esc>"])}`,
      "s", "d", "d a", "delete", "y", "j", "join", `g/${pick(WORDS)}/d`, `g/${pick(WORDS)}/s/o/0/`, `v/${pick(WORDS)}/d`, `g!/${pick(WORDS)}/j`,
      `g/${pick(WORDS)}/norm Ax`, "sort", "sort!", "sort u", "sort n", "sort i", "sort /o/", "sort x", "norm dw", "norm! x", "normal ihey", "u", "undo", "red",
      "noh", "reg", "registers a", "marks", "delm a", "delmarks a-c", "delm", "set tw=20", "set pcre?", "set nopcre", "set pcre", "set tw?", "set foo", "set",
      "nmap x dd", "map Q x", "imap jk <lt>Esc>", "vmap v y", "unmap Q", "nmapclear", "nonsense", "", "start", "start!", "w", "ve", "colo", "map a", "k",
      "nnoremap ; :", "map :zz :d", "zz",
    ]);
    return `:${at}${what}${pick(["<CR>", "<CR>", "<CR>", "<CR>", "<CR>", "<CR>", "<Esc>", "<C-c>"])}`;
  };
  const operator = () =>
    register() + times() +
    pick([
      "d", "d", "d", "y", "y", "c", "c", ">", "<lt>", "=", "gu", "gU", "g~", "gq", "gw", "zf", "g?", "gc", "!",
    ]);
  const operate = () => {
    const by = operator();
    const isChange = by.endsWith("c") && !by.endsWith("gc");
    const last = by.replace(/^("." *)?\d*/u, "").replace("<lt>", "<");
    const over = pick([motion(), motion(), object(), object(), last === "<" ? "<lt>" : last.slice(-1), search()]);
    return by + over + (isChange ? typed() : "");
  };
  const act = () =>
    register() + times() +
    pick([
      ..."xXDYpPpPJuu..~", "gJ", "gp", "gP", "[p", "]p", "<C-r>", "<C-a>", "<C-x>", "zz", "zt", "zb", "z.", "z-", "z<CR>", "<C-e>", "<C-y>", "gv", "gn", "gN",
      `r${letter()}`, "r<CR>", "ma", "mb", "mA", "<C-o>", "<C-i>", "<Esc>", "&", "@:", "gUU", "guu", "g~~", "zo", "za", "Z", "gx", "ga",
      "<wait-300>", "<wait-600>", "<Del>",
    ]);
  const visual = () => {
    let keys = pick(["v", "v", "V", "V", "<C-v>", "<C-q>", "gv"]);
    for (let left = random(4); left > 0; left -= 1) keys += pick([motion, motion, object, () => pick(["o", "O", "v", "V", "<C-v>"])])();
    return (
      keys + register() +
      pick([
        ..."dyxcsCSDXYRpPJ~uUr><=IAo", "ra", "gu", "gU", "g~", "gJ", "gq", "gv", "<Esc>", "<C-c>", ":", "gw", "<C-a>", "g<C-a>", "g<C-x>", "$A", "iw", "*", "n", "gn", "g?",
      ]) + (random(2) === 0 ? typed() : "")
    );
  };
  const record = () => {
    const name = pick([..."abq"]);
    return `q${name}${some(1 + random(3))}q${pick(["", "2"])}@${pick([name, "@", ":", name])}`;
  };
  const outside = () => pick([`<select-${random(80)},${random(80)}>`, `<select-${random(80)},${random(80)}>`, "<paste-new>", "<wait-16000>"]);
  const kinds = [
    [14, motion], [14, operate], [14, act], [8, insert], [8, visual], [5, ex], [4, search], [1, record], [1, outside],
  ];
  const total = kinds.reduce((sum, [weight]) => sum + weight, 0);
  function some(count) {
    let keys = "";
    for (; count > 0; count -= 1) {
      let left = random(total);
      keys += kinds.find(([weight]) => (left -= weight) < 0)[1]();
    }
    return keys;
  }
  const lines = Array.from({ length: random(8) === 0 ? 30 : 1 + random(9) }, () => pick(LINES));
  return [lines.join("\n"), some(3 + random(10))];
}
