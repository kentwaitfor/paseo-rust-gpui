/**
 * The lines of Paseo's package in a short form. The older languages can cut a character such as an emoji in half.
 * Text in Rust cannot do that, so there the whole character belongs to the first part.
 */
export function compact(lines) {
  return lines.map((line) => {
    const tokens = [];
    for (let { text, style } of line) {
      const before = tokens.at(-1);
      if (before && /[\ud800-\udbff]$/.test(before[0]) && /^[\udc00-\udfff]/.test(text)) {
        before[0] += text[0];
        text = text.slice(1);
        if (text === "") continue;
      }
      tokens.push([text, style]);
    }
    return tokens;
  });
}

/**
 * Whether Paseo's package may never come back from this code. In TOML that happens if a line break other than `\n` is
 * where it goes on reading a string.
 */
export function mayFreeze(code, file) {
  return /toml$/i.test(file) && /(?:^|\n|["']|\\[^])[\r\u2028\u2029]/.test(code);
}
