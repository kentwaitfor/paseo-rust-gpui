/** Random numbers below a limit, the same ones for the same seed. */
export function randomNumbers(seed) {
  let state = seed >>> 0;
  return (limit) => {
    state = (state + 0x6d2b79f5) >>> 0;
    let value = Math.imul(state ^ (state >>> 15), state | 1);
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
    return ((value ^ (value >>> 14)) >>> 0) % limit;
  };
}

const STARTS = [
  "", "", "", " ", "  ", "   ", "    ", "\t", "> ", ">", "> > ", "- ", "* ", "+ ", "1. ", "2) ", "1) ", "10. ", "-\t",
  "  - ", "   > ", "     ", "      ", "1.", "-", "-   ", "-      ", "\t\t", ">\t", "- [ ] ", "- [x] ", "* [X]\t", "1. [ ] ",
];
const PIECES = [
  "text", "a *b* c", "**a", "b**", "***x** y*", "_a_b_", "`c`", "`", "``", "` ", " `", "# h #", "&amp;", "&#12;", "&x",
  "&copy;", ";", "\\", "\\*", "\\\\", "a  ", "a\\", "  ", "\t", "é*é*", "“*a*”", "😀*😀*", "*\u00a0a*", "\u2028", " \u2028 ",
  "*a _b* c_", "****", "__a__b", "(((a", "))", "***a*b**c", "x*y**z*", "*", "**", "***", "_", "__", "~~", "~~a~~", "~a~",
  "~~~", "~", "||", "||a||", "|", "$", "$$", "$a$", "$$b$$", "$1 and $2", "[a]", "[b c]", "[x](y \"z\")", "![i](j)", "[r][a]",
  "[t][]", "[u", "](v)", "[", "]", "![", "](", "][", "](<b", "](b(c)d)", "](b\\)c)", "](a 'b", "')", "[[a]]", "<http://a.b>",
  "<a@b.test>", "<a", ">", "http://a.b", "https://a.com/b_c_d?e=f&g", "http://a.b/(c)", "(http://a.b/c)", "http://a:b@c.d/",
  "ftp://localhost:80/x.", "www.a.com", "www.a", "www.b.c/d)e", "a@b.test", "a.b-c+d@e.f.test", "*http://a.b*", "http://a.b/*c*",
  "www.a.com/~~d~~", "[http://a.b](c)", "[www.a.com](d)", "a@b.test*", ":", "://", "@", ".", "www.", "http://", "1", "a", "b",
];
const LINES = [
  "", "", "", "```", "````js x", "~~~", "~~~ `", "``` a&amp;b\\*", "# h #", "#", "## h ##  ", "###### a", "#a", "===", "---",
  "- - -", "***", "___ x", "--", "=", "[a]: b", "[a]:", "[b\tC]: <u r l> 'x'", "[B c]: /u \"t\" z", "[a]: x (y", "z)", "<u r l>",
  "'t'", "\"title", "more\"", "(x) y", "|a|b|", "|-|-|", "a|b", "-|-", ":-:|--:", "|:--|", "|a \u2028 b|`c|d`|\\||", "|x|", "<div>",
  "</div>", "<div", "<!-- x", "-->", "<!-- x -->", "<?p", "?>", "<!X y>", "<![CDATA[", "]]>", "<script>", "</script>", "<pre",
  "<a b='c'>", "<a b=\"", "\">", "<x-y/>", "<video src=\"a.mp4\">", "<video controls src=b></video>", "<video>", "[!NOTE]",
  "[!tip] x", "> [!Warning]", "> [!CAUTION]  ", "$$", "$$x", "y$$", "$$z$$",
];

export function randomDocument(random) {
  const pick = (list) => list[random(list.length)];
  let text = "";
  for (let lines = 1 + random(12); lines > 0; lines--) {
    for (let count = random(3); count > 0; count--) text += pick(STARTS);
    if (random(2)) text += pick(LINES);
    else for (let count = 1 + random(7); count > 0; count--) text += pick(PIECES) + (random(3) ? "" : " ");
    text += random(20) ? "\n" : pick(["\r\n", "\r", ""]);
  }
  return random(3) ? text : text.replace(/[\r\n]+$/, "");
}

/** The text with some pieces left out, moved or added. */
export function brokenVersion(text, random) {
  let result = text;
  for (let count = 1 + random(6); count > 0; count--) {
    const from = random(result.length + 1);
    const to = Math.min(result.length, from + random(20));
    const piece = [
      () => "",
      () => PIECES[random(PIECES.length)],
      () => `\n${STARTS[random(STARTS.length)]}`,
      () => `\n${LINES[random(LINES.length)]}\n`,
      () => result.slice(from, to) + result.slice(from, to),
    ][random(5)]();
    result = result.slice(0, from) + piece + result.slice(random(2) ? to : from);
  }
  return result;
}
