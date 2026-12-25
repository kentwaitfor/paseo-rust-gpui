// Gives random tool calls to the parts of the original app that show them, and writes down what they say. The Rust
// client has to say the same: see paseo-chat/tests/calls.rs.
//
//   node record-calls.mjs <Paseo's source, at the version of the port> <file> [--calls 300] [--seed 1]

import { writeFileSync } from "node:fs";
import { types, parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { calls: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { ToolCallDetailsContent } from "@/components/tool-call-details";
  export { buildToolCallPresentation } from "@/tool-calls/presentation";
  export { resolveToolCallIconName } from "@/utils/tool-call-icon-name";
  export { getPaseoToolTargetAgentId } from "@getpaseo/protocol/paseo-tool-presentation/index";
`, {
  react: `
    export const useMemo = (make) => make();
    export const useCallback = (made) => made;
    export const useState = (first) => [typeof first === "function" ? first() : first, () => {}];
    export const useRef = (current) => ({ current });
    export const useEffect = () => {};
    export const useSyncExternalStore = (_, get) => get();
    export const memo = (part) => part;
  `,
  "react/jsx-runtime": `
    export const jsx = (type, props, key) => ({ type, props, key });
    export const jsxs = jsx;
    export const Fragment = "Fragment";
  `,
  "react-native": `
    export const [View, Text, ScrollView] = ["View", "Text", "ScrollView"];
    export const Platform = { OS: "web", select: (all) => all.web ?? all.default };
  `,
  "react-i18next": `
    import { en } from "@/i18n/resources/en";
    const t = (key) => key.split(".").reduce((found, part) => found[part], en);
    export const useTranslation = () => ({ t });
  `,
}, ["tool-call-details.tsx"]);

/** All texts that a part draws, in order. */
function texts(part) {
  if (Array.isArray(part)) return part.flatMap(texts);
  if (part === null || part === undefined || typeof part === "boolean") return [];
  if (typeof part !== "object") return [String(part)];
  const { type, props } = part;
  if (type === "Text") return [texts(props.children).join("")];
  if (types.isProxy(type)) {
    if (props.diffLines) return ["(a change)"];
    if (props.lines) return [`(a file from line ${props.startLine})`];
    return texts(props.children);
  }
  return texts(typeof type === "function" ? type(props) : props.children);
}

const NAMES = [
  "Bash", "Read", "task", " Task ", "thinking", "terminal", "Terminal", "speak", "web_search", "my-own.tool", "a__b", "x_y-z", "ÄTHER_x", "a:b", "",
  "mcp__other__create_agent", "mcp__paseo__speak", "paseo.speak", "paseo.", "paseo_create_agent", "paseo_new-kind", "paseo__x", "mcp__paseo__a__b",
  "mcp__paseo_dev__new-kind_of.tool", "PASEO.Kill_Agent",
];
const TOOLS = [
  "create_agent", "send_agent_prompt", "subscribe_agent", "list_agents", "update_agent", "set_agent_mode", "respond_to_permission",
  "create_workspace", "update_workspace", "archive_workspace", "create_terminal", "send_terminal_keys", "change_request_update", "create_schedule",
  "update_schedule", "list_providers", "inspect_provider", "browser_click", "browser_resize", "browser_select", "browser_upload", "browser_wait",
];
const KEYS = [
  "title", "initialPrompt", "prompt", "agentId", "query", "workspaceId", "cwd", "name", "modeId", "branchName", "branch", "path", "url", "keys",
  "command", "cron", "id", "provider", "ref", "value", "text", "filePaths", "width", "height", "status", "permission", "metadata", "labels",
  "someNewKey", "some_other-key", "_x", "aB2C", "Zed", "zed", "zeD", "k2", "k10", "timeoutMs", "limit",
];
const FILE_COMMANDS = [
  "cat a.txt", " head -n 5 b.rs ", "head -n5 b.rs", "tail x y", "tail -f x y", "cat", "cat -", "cat a | wc", "wc -l", "ls a", "md5sum a b c", "",
  "nl --all x y", "git status\n\n",
];

function call(seed) {
  const random = randomFrom(seed);
  const pick = (list) => list[Math.floor(random() * list.length)];
  const maybe = (value, chance = 0.5) => (random() < chance ? value : undefined);
  const text = () => pick([
    "", " ", "word", "two  words\n and more ", "\n\nafter lines\n", "long ".repeat(40), "x".repeat(130), `${"y".repeat(118)}😀😀`, `${" ".repeat(490)}far`, "ü 😀",
    '{"a": 1, "status": "ok"}', "null",
  ]);
  const plain = () => pick([null, true, false, 0, 1.5, 42, text(), text(), text()]);
  const object = (depth) => Object.fromEntries(
    Array.from({ length: Math.floor(random() * 6) }, () => [pick(KEYS), value(depth + 1)]),
  );
  const value = (depth = 0) => {
    if (depth > 2 || random() < 0.6) return plain();
    return random() < 0.4 ? Array.from({ length: Math.floor(random() * 4) }, () => value(depth + 1)) : object(depth);
  };
  const path = () => pick(["/work/app/src/a.ts", "/work/app", "/work/application/b", "C:\\work\\app\\c", "relative.md", ""]);
  const output = () => pick([
    value, value, () => null, () => ({ structuredContent: value() }), () => ({ content: [{ type: "text", text: text() }] }),
    () => ({ content: [{ type: "text", text: JSON.stringify(object(0)) }] }), () => ({ content: [] }), () => ({ content: [{ type: "image" }] }),
  ])();
  const unknown = () => ({ type: "unknown", input: random() < 0.7 ? object(0) : value(), output: output() });
  const detail = () => pick([
    unknown, unknown, unknown, unknown,
    () => ({ type: "shell", command: random() < 0.6 ? pick(FILE_COMMANDS) : text(), output: maybe(text()) }),
    () => ({ type: "read", filePath: path(), content: maybe(text()), offset: maybe(pick([1, 20])) }),
    () => ({ type: "edit", filePath: path(), oldString: maybe(text()), newString: maybe(text()), unifiedDiff: maybe("@@ -1 +1 @@\n-a\n+b", 0.3) }),
    () => ({ type: "write", filePath: path(), content: maybe(text()) }),
    () => ({
      type: "search", query: text(), content: maybe(text()), filePaths: maybe(pick([[], ["a", "b"]])), annotations: maybe(pick([[], ["one", "two"]])),
      webResults: maybe(pick([[], [{ title: "A", url: "https://a.example" }, { title: "B", url: "https://b.example" }]])),
    }),
    () => ({ type: "fetch", url: pick(["", "https://example.com"]), result: maybe(text()), codeText: maybe("OK", 0.2) }),
    () => ({ type: "worktree_setup", worktreePath: "/w", branchName: pick(["", "feature"]), log: "", commands: [] }),
    () => ({ type: "sub_agent", subAgentType: maybe(pick(["", "explore"])), description: maybe(text()), log: "" }),
    () => ({ type: "plain_text", label: maybe(text()), text: maybe(text()), icon: maybe(pick(["bot", "sparkles", "eye", "mic_vocal"])) }),
    () => ({ type: "plan", text: text() }),
  ])();
  const own = () => pick([(tool) => `mcp__paseo__${tool}`, (tool) => `paseo.${tool}`, (tool) => `paseo_${tool}`])(pick(TOOLS));
  const status = pick(["completed", "completed", "running", "failed", "canceled"]);
  const data = JSON.parse(JSON.stringify({
    provider: "claude", callId: "call", name: random() < 0.5 ? own() : pick(NAMES), status, detail: detail(),
    error: status === "failed" ? pick([text(), { content: text() }, { message: "bad", code: 7 }, 0, false, ["a"]]) : null,
    mcp: maybe({ server: pick(["paseo", " Paseo_x ", "other"]), tool: pick(["Create_Agent", "speak", "newer.one", ""]) }, 0.15),
    metadata: maybe(pick([{ approved: true }, { approved: false }, { subAgentActivity: text() }, {}])),
  }));
  const folder = maybe(pick(["/work/app", "/work/app//", "C:\\work\\app", ""]));
  const agent = maybe(pick(["Helper", " "]), 0.3);
  const about = {
    toolName: data.name, mcp: data.mcp, status, error: data.error, detail: data.detail, metadata: data.metadata, cwd: folder, targetAgentTitle: agent,
  };
  const shown = app.buildToolCallPresentation({ ...about, resolveIcon: app.resolveToolCallIconName });
  const open = app.ToolCallDetailsContent({
    borderless: true, toolName: data.name, mcp: data.mcp, detail: shown.detail, errorText: shown.errorText, showLoadingSkeleton: shown.isLoadingDetails,
  });
  return {
    call: data, folder, agent,
    told: {
      label: shown.displayName, about: shown.summary, sign: shown.icon, isWaiting: shown.isLoadingDetails, opens: shown.canOpenDetails,
      file: shown.openFilePath ?? undefined, outcome: shown.planOutcome, target: app.getPaseoToolTargetAgentId(data.name, data.detail, data.mcp) ?? undefined,
      texts: texts(open),
    },
  };
}

const calls = Array.from({ length: Number(values.calls) }, (_, index) => call(Number(values.seed) * 1_000_000 + index));
writeFileSync(file, calls.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${calls.length} calls`);
