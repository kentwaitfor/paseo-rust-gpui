/** Returns a function that puts a few random mistakes into code, always the same ones for the same seed. */
export function codeBreaker(seed) {
  let state = seed;
  /** A whole number below `limit`. */
  function random(limit) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.floor((state / 2 ** 32) * limit);
  }

  // Cuts, repeats, moves or adds a few pieces.
  return function breakCode(code) {
    let broken = code;
    for (let count = 1 + random(4); count > 0; count--) {
      const at = random(broken.length + 1);
      const length = random(random(4) === 0 ? 400 : 12);
      const from = random(broken.length + 1);
      const piece = broken.slice(from, from + length);
      const marks = "(){}[]<>'\"`;:,./\\*#$@!?=-+&|%^~ \n\t\r0aé😀\u00a0\u2028";
      const added = [...marks][random([...marks].length)];
      const change = random(4);
      if (change === 0) broken = broken.slice(0, at) + broken.slice(at + length);
      if (change === 1) broken = broken.slice(0, at) + piece + broken.slice(at);
      if (change === 2) broken = broken.slice(0, at) + added + broken.slice(at);
      if (change === 3) broken = broken.slice(0, at) + added + broken.slice(at + 1);
    }
    if (random(10) === 0) broken = broken.slice(random(broken.length + 1));
    return broken.toWellFormed().replaceAll("\ufffd", "?");
  };
}
