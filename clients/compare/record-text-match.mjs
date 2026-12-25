// Looks for random words in random texts with the original's own search, and writes down how well they fit. The Rust
// client has to say the same: see paseo-text-match/tests/found.rs.
//
//   node record-text-match.mjs <Paseo's source, at the version of the port> <file> [--stories 300] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export {
    fuzzyPolicyForToken, scoreMatch, scoreTextFields, textFieldsMatchClass, tokenizeQuery,
  } from "@getpaseo/protocol/search/text-match";
  export { findHighlightRanges, toHighlightSegments } from "@/components/ui/highlighted-text-segments";
`);

const WORDS = [
  "paseo", "babysit", "label", "as", "design", "main", "rename", "workspace", "to", "top", "configuration", "a", "42", "#12", "fix-42-retries",
  "gpt-5.1", "owner/alpha", "Über", "ΟΔΟΣ", "日本語", "feature/pull-request", "OpenAI", "naïve", "b2b", "x_y", "aab", "abab",
];
const SPACES = [" ", " ", " ", "  ", "\t", "\u00a0", "\ufeff", "\u0085", "-", "/", ""];

function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const joined = (words, spaces) => words.map((word, index) => (index ? pick(spaces) : "") + word).join("");
  // Behind the first of these, the original marks one place too late. That can be in the middle of the second.
  const known = [...WORDS, pick(["İstanbul", "😀"])];
  const some = (most) => Array.from({ length: Math.floor(random() * (most + 1)) }, () => pick(known));
  const fields = Array.from({ length: 1 + Math.floor(random() * 3) }, () => joined(some(5), SPACES));
  const own = fields.join(" ").split(/[\s/-]+/).filter(Boolean);

  /** Somebody writes a part of a word, leaves letters out, or makes a mistake. */
  const wanted = () => {
    const letters = [...(random() < 0.85 && own.length > 0 ? pick(own) : pick(known))];
    const at = Math.floor(random() * letters.length);
    const how = random();
    if (how < 0.2) letters.length = at + 1;
    else if (how < 0.3) letters.splice(0, at);
    else if (how < 0.45) letters.splice(at, 1);
    else if (how < 0.6) letters.splice(at, 2, ...letters.slice(at, at + 2).reverse());
    else if (how < 0.7) letters.splice(at, 1, pick([..."aeiz1"]));
    else if (how < 0.8) return letters.filter(() => random() < 0.7).join("");
    const word = letters.join("");
    return random() < 0.2 ? word.toUpperCase() : word;
  };
  const query = pick(["", "", " "]) + joined(Array.from({ length: pick([1, 1, 1, 2, 3]) }, wanted), [" ", " ", "  ", "\u0085", "\ufeff"]);

  const looks = [{}, { subsequence: false }, { typoTolerant: true }, { typoTolerant: true, subsequence: false }];
  const words = app.tokenizeQuery(query);
  const numbers = (score) => score && [score.tier, score.offset, score.spread ?? 0];
  const score = (word, field, { subsequence, typoTolerant }) =>
    numbers(app.scoreMatch(word, field, { subsequence, fuzzy: typoTolerant ? app.fuzzyPolicyForToken(word) : null }));
  return {
    query, fields, words,
    looks: looks.map((look) => ({
      scattered: look.subsequence !== false, mistakes: look.typoTolerant === true,
      scores: words.map((word) => fields.map((field) => score(word, field, look))),
      together: numbers(app.scoreTextFields(query, fields, look)),
      closeness: app.textFieldsMatchClass(query, fields, look),
      marked: fields.map((field) => app.toHighlightSegments(field, app.findHighlightRanges(query, field, look))
        .filter(({ marked }) => marked).map(({ start, text }) => [start, start + text.length])),
    })),
  };
}

const stories = Array.from({ length: Number(values.stories) }, (_, index) => story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const found = stories.flatMap(({ looks }) => looks).flatMap(({ scores }) => scores.flat(2 - 1)).filter(Boolean);
const tiers = found.reduce((all, [tier]) => ({ ...all, [tier]: (all[tier] ?? 0) + 1 }), {});
console.log(`${stories.length} stories, found by tier: ${JSON.stringify(tiers)}`);
