// Writes random texts with commands and files in the original's own code, and records what it finds in them and offers.
// The Rust client has to say the same: see paseo-completion/tests/stories.rs.
//
//   node record-completion.mjs <Paseo's source, at the version of the port> <file> [--stories 300] [--seed 1]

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
    applySlashCommandReplacement, filterAndRankCommandAutocompleteEntries, filterInlineSkillCommandEntries, findActiveSlashCommand,
  } from "@/utils/agent-command-autocomplete";
  export { applyFileMentionReplacement, findActiveFileMention } from "@/utils/file-mention-autocomplete";
  export { CLIENT_SLASH_COMMANDS, resolveClientSlashCommand } from "@/client-slash-commands";
  export { mergeSlashCommandSources } from "@/plugins/client-slash-commands/model";
  export { findHighlightRanges, toHighlightSegments } from "@/components/ui/highlighted-text-segments";
`);

const NAMES = [
  "compact", "Compact", "context", "code-review", "code_review", "review", "init", "exit", "new", "clear-cache", "cost", "q", "quit-all",
  "mcp:list", "mcp:add", "plan", "a", "a1", "a10", "a2", "über", "release-notes", "Zed",
];
const PIECES = [
  " ", " ", "\n", "\t", "\u00a0", "\ufeff", "\u0085", "/", "/", "/", "@", "@", "@", "\"", "'", "<", "co", "comp", "re", "c", "x", "a", "nw", "exi", "src/li",
  "me", "+", "_", "-", ".", "é", "😀", "/exit", "/new", "/q",
];
const PATHS = ["src/lib.rs", "docs", "a \"quoted\" name.md", "é.txt"];

function story(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const some = (most) => Array.from({ length: Math.floor(random() * (most + 1)) }, () => pick(PIECES)).join("");
  // Mostly something that is found, with anything around it.
  const name = [...pick(NAMES)].filter(() => random() < 0.8).slice(0, Math.floor(random() * 6)).join("");
  const text = pick(["", "", some(4), `${some(3)} `]) + pick(["/", "/", "@", ""]) + name + (random() < 0.3 ? some(3) : "");
  const letters = [...text];
  // The caret of a text field is never inside of a letter.
  const caret = (random() < 0.6 ? letters : letters.slice(0, Math.floor(random() * (letters.length + 1)))).join("").length;
  const known = NAMES.filter(() => random() < 0.6);
  const commands = known.map((name) => ({ name, description: "", argumentHint: "", kind: random() < 0.5 ? "skill" : "command" }));
  const isDraft = random() < 0.3;
  const hasAttachments = random() < 0.2;

  const slash = app.findActiveSlashCommand({ text, cursorIndex: caret });
  const mention = app.findActiveFileMention({ text, cursorIndex: caret });
  const offered = () => {
    const provider = commands.map((command) => ({ source: "provider", command }));
    const merged = app.mergeSlashCommandSources({ builtIn: app.CLIENT_SLASH_COMMANDS, plugins: [], provider: commands, onPluginCollision() {} })
      .filter((entry) => !isDraft || entry.source !== "built-in")
      .map((entry) => (entry.source === "built-in" ? { ...entry, source: "client" } : entry));
    const all = slash.position === "inline" ? app.filterInlineSkillCommandEntries(provider) : merged;
    return app.filterAndRankCommandAutocompleteEntries(all, slash.query).map(({ source, command: { name } }) => ({
      isOwn: source === "client", name,
      marked: app.toHighlightSegments(name, app.findHighlightRanges(slash.query, name))
        .filter(({ marked }) => marked).map(({ start, text: part }) => [start, start + part.length]),
    }));
  };
  const path = pick(PATHS);
  return {
    text, caret, commands: commands.map(({ name, kind }) => [name, kind === "skill"]), isDraft, hasAttachments, path,
    slash: slash && [slash.start, slash.query],
    mention: mention && [mention.start, mention.query],
    offered: slash && offered(),
    withCommand: slash && app.applySlashCommandReplacement({ text, command: slash, commandName: "compact" }),
    withFile: mention && app.applyFileMentionReplacement({ text, mention, relativePath: path }),
    sent: app.resolveClientSlashCommand({ text, hasAttachments })?.name ?? null,
  };
}

const stories = Array.from({ length: Number(values.stories) }, (_, index) => story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const count = (name) => stories.filter((one) => one[name]?.length > 0).length;
console.log(`${stories.length} stories: ${["slash", "mention", "offered", "sent"].map((name) => `${count(name)} ${name}`).join(", ")}`);
