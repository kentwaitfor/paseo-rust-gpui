// Random texts for each step of the preparation, with options.

import { randomDocument } from "./random.mjs";

/** Math, HTML and tables, and what may stop them. */
const PIECES = [
  "$", "$", "$$", "$$", "\\(", "\\)", "\\[", "\\]", "\\", "\\$", "`", "``", "```", "```math\n", "~~~math\n", "~~~\n", "```\n",
  "\n", "\n", "\n\n", "\r\n", "> ", "> ", "- ", "  ", "    ", "\t", "1. ", "2) ", "| ", "|", "||", "\n|-|-|\n",
  "\n| --- | :-: |\n", "x", "y^2", "10", "5/mo", "3k", "20 ", "PATH ", "HOME=", "foo bar", "abc def", "中", "文", "。", "é",
  "😀", "=", "+", "%", "\\%", " ", "!", "![", "[", "]", "(", ")", "](", "<b>", "</b>", "<i>", "</em>", "<br>", "<br/>",
  "<BR />", "<p>", "</p>", "<div>", "</div>", '<div class="é">', "<details>", "</details>", "<summary>", "</summary>",
  "<code>", "</code>", "<code class=x>", '<a href="https://a.b/c?x=1&amp;y&copy=2">', "<a href=x/>", "<a>", "</a>",
  "<img src=\"a.png\" alt='b [c] &lt;'>", '<img alt="q">', "<img src=x>", "<table>", "</table>", "<tr>", "</tr>", "<td>",
  "</td>", "<th>", "</th>", "<h2>", "</h2>", "<li>", "<ul>", "</ul>", "<!--", "-->", "<!-- é -->", "<!-- a\nb -->",
  "<x y=1>", "<", "&amp;", "&lt;", "&#35;", "&nope;", "&#x41;", "# ", "---", "===", "*", "**", "_", "https://a.b/c",
  "<https://a.b>", "a@b.test", "\\|", "\u200a", "\u2028", "word ", "text", "[ref]: http://x.y\n", "\\<b>", "-", "1", "<pre>",
  "</pre>",
];
const IN_LINKS = [
  "a", "b.rs", "src", "c.ts", "README.md", "x.tsx", ".env", ".", "..", "/", "/", "/", "\\", "~/", "C:\\", "C:/", "c:", ":",
  "12", ":3", ":12:4", "-14", "-", "#L3", "#L3-L9", "#L4C2-5", "#", "?", "%20", "%", "%zz", "%E3%81%82", "(12)", "(3,4-9)",
  " line 4", " lines 3-7", " ", "file://", "file:", "sandbox:", "SANDBOX:/", "https://", "http://", "a.b", "example.com",
  "mailto:", "tel:55", "javascript:", "vscode:", "foo:", "/w/p", "/w", "/w/p/", "w", "日本", "é", "😀", "'", '"', "`", "+",
  "@", "_", "~", "에서", "는", "입니다", "이다", "을", "。", "、", "(", ")", "<", ">", ",", ".rs", ".ts", ".tsx", ".c", "#12",
  "!3", "o/r#4", "acme", "\n", "\u2028", "%TEMP%/", "0", "00",
];
/** Images, links to files and tables without a line before them. */
const SHOWN = [
  "`/w/p/a.rs`", "[x](/w/p/a.rs)", '[x](/w/p/b "")', "![i](a.png)", "![i](a.svg)", "\n![i](b.png)\n",
  "[![i](c.jpeg)](http://x.y)", "![r][ref]", "[ref]: /w/p/z.png\n", "[t][ref]", "`/review`", "`b.rs:3`", "` src/a.ts `",
  "| a || b |\n|-|-|\n|| c |\n", "text\n| a | b |\n|-|-|\n| 1 |  |\n", "> text\n> |a|b|\n> |-|-|\n", "&lt;&amp;", "||x||",
  "&nbsp;&#10;&bogus;", "[a](https://x.y/z)", "[a](http://x.y)", "[](javascript:1)", "<https://a.b>",
  "![d](data:image/png;base64,xx)", "\\\n", "[q](/w/p/é.md)", "[w](</w/p/a b> 'ti')", " /w/p/a.rs:3 ", " o/r#4 ", " src/b.ts",
];
/** What is left open while it is written. */
const GROWING = [
  "> [!NOTE]\n", "> [!WAR", "**bold**", "***x***", "__u__", "~~s~~", "~~~~", '[link](http://a.b "t")', "![img](a.png)",
  "| a | b |\n| - | - |\n| 1 | 2 |\n", "> | a |\n> | - |\n> | 1 |\n", "- [ ] task\n",
  "1. a\n   - b\n     ```js\n     x\n     ```\n", "```js\nlet x;\n```\n", "````\n```\n````\n", "$$\nx\n$$\n", "\\[\na\n\\]\n",
  "\\(x\\)", "$a$", "`code`", "``a`b``", "Title\n===\n", "Title\n---\n", "# H\n", "## **b**\n",
  "<details>\n<summary>s</summary>\n\nx\n\n</details>\n", "<br>", "<!-- c -->", '<span class="a">', "[a]: http://b.c\n",
  "* * *\n", "***\n", "para one\n\npara two\n", "> q\n> r\n", "- a\n- b\n\n  c\n", "snake_case_word", "2*3*4", "\r\n", "\r",
  "e.g. **a _b c_ d** e", "[**b** `c`](u)", "[a][b]", "\\*", "é**é**", "“**q**”",
];

/** Characters of several parts, and code that ends. */
const REVEALED = [
  "```js\n", "```\n", "```", "``", "`", "~~~\n", "~~~~\n", "~", "    ```\n", "- ```\n", "  ```\n", "1. ~~~\n", "   ~~~\n", "> ```\n> a\n",
  "code\n", "\n", "\n\n", "\r\n", "\r", "text ", "🇯🇵", "🇯", "👨‍👩‍👧", "👍🏽", "❤️", "\u200d", "e\u0301", "가", "कः", "क्ष", "ก็", "😀", " ",
];

/** What the addresses of pictures are made of. */
const IN_PATHS = [
  "a.png", "b", "docs", "/", "/", "\\", "\\\\srv\\x", "\\\\SRV/X\\", "//srv/x/", "\\\\?\\UNC\\srv\\x\\", "\\\\?\\C:\\", "\\\\.\\", "C:\\",
  "c:/w/", "C:%5C", "c:%2f", "%5C", "%2F", "%20", "%zz", " ", "..", "../", "./", ".", "~", "~/", "?x=1", "#y", "file:", "file://",
  "file:///", "FILE:///", "file:///C:/", "http://a.b/", "data:image/png;base64,xx", "blob:x", "/w/p", "/w/p/", "é", "日本", "%E3%81%82",
];

export const STEPS = ["outline", "math", "blocks", "html", "find", "classify", "source", "show", "stream", "picture", "reveal"];

/**
 * What a step reads must be the same for both, so it is without broken characters. A byte order mark at the start
 * makes the original count all places one off, and is text for the port.
 */
const clean = (text) => text.replace(/^\ufeff/, "").toWellFormed();

export function randomOptions(step, random) {
  const pick = (list) => list[random(list.length)];
  if (step === "outline") return pick([{ html: true }, { html: true, tables: true }, { html: false }]);
  if (step === "reveal") {
    const wait = () => pick([4, 8, 16, 17, 17, 33, 60, 200, 400]);
    return { lumps: Array.from({ length: 1 + random(8) }, () => [random(60), Array.from({ length: random(5) }, wait)]) };
  }
  if (["math", "blocks", "html", "stream"].includes(step)) return {};
  return {
    workspace: pick([null, "/w/p", "/w/p/", "/", "C:\\w\\p", "c:/w", "", "~/x", "/w//p", "\\\\srv\\x"]),
    folder: pick([null, "/w/p/docs", "docs/a", "C:/x", "~", "/", "../k", "C:"]),
    written: !random(2),
    address: !random(2),
    https: !random(3),
    sigils: pick(["", "#", "#!", "!"]),
    commands: pick([[], ["review", "b.rs"]]),
    hidesSvg: !random(3),
  };
}

export function randomText(step, random) {
  const pick = (list) => list[random(list.length)];
  const some = (list, count) => Array.from({ length: count }, () => pick(list)).join("");
  const markdown = () => {
    if (!random(7)) return randomDocument(random);
    // A few that come often meet each other more.
    const often = Array.from({ length: 6 }, () => pick(PIECES));
    const count = 1 + random(random(3) ? 14 : 60);
    return Array.from({ length: count }, () => pick(random(2) ? often : PIECES)).join("");
  };
  switch (step) {
    case "outline":
      return clean(randomDocument(random));
    case "find":
    case "classify":
      return clean(some(IN_LINKS, 1 + random(random(5) ? 7 : 18)));
    case "picture":
      return clean(some(IN_PATHS, 1 + random(6)));
    case "source":
    case "show": {
      const characters = [...markdown()];
      for (let count = 1 + random(4); count > 0; count--) characters.splice(random(characters.length + 1), 0, pick(SHOWN));
      return clean(characters.join(""));
    }
    case "reveal":
      return clean(Array.from({ length: 1 + random(30) }, () => pick(random(3) ? REVEALED : PIECES)).join(""));
    case "stream": {
      let text = random(3) ? "" : markdown().slice(0, 120);
      for (let count = 1 + random(7); count > 0; count--) {
        text += pick(GROWING) + (random(3) ? "" : pick([" ", "\n", "\n\n", "  ", "x", "> ", "- "]));
      }
      return clean(text);
    }
    default:
      return clean(markdown());
  }
}
