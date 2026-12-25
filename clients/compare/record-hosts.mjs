// Writes down what the original app's form for a direct connection makes of random typing and
// pasting, for the tests of paseo-hosts. The form is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-hosts.mjs <clone> [--stories 400] [--seed 1] > ../paseo-hosts/tests/original-forms.jsonl

import { createRequire, registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "400" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parity = createRequire(new URL("../../parity/package.json", import.meta.url));
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@getpaseo/protocol/")) return { url: pathToFileURL(parity.resolve(name)).href, shortCircuit: true };
    if (name.startsWith("@/")) return { url: pathToFileURL(path.join(app, `${name.slice(2)}.ts`)).href, shortCircuit: true };
    return next(name, context);
  },
});
const original = await import(pathToFileURL(path.join(app, "hosts/add-host/internal/direct-connection.ts")).href);

const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];
const some = (share, make) => (chance(share) ? make() : "");

const host = () => pick(["localhost", "box", "BOX", "10.0.0.7", "[::1]", "[fe80::1]", "::1", "a b", "münchen", "", "me@box", "[x]", "[::1", "1.2.3"]);
const port = () => pick(["6767", "443", "80", "0", "65535", "65536", "00080", "", "x", "9 ", "-1", "99999999999999999999"]);
const word = () => pick(["pw", "a b", "a%20b", "%zz", "ü", "a+b", "", "x&y", "p:q"]);
const query = () => {
  const parts = [some(0.5, () => `ssl=${pick(["true", "false", "TRUE", "1"])}`), some(0.5, () => `password=${word()}`), some(0.1, () => "other=1")];
  return `?${parts.filter(Boolean).join("&")}`;
};
const address = () =>
  some(0.7, () => pick(["tcp://", "tcp://", "http://", "https://", "ws://", "WSS://", "ftp://", "x y://"])) +
  some(0.15, () => `${pick(["me", ""])}${some(0.7, () => `:${word()}`)}@`) +
  host() +
  some(0.7, () => `:${port()}`) +
  some(0.3, () => pick(["/", "//", "/ws", "/a/b"])) +
  some(0.4, query) +
  some(0.05, () => "#part");

const ROUTE = `rt-${"a2".repeat(26)}`;
function offer() {
  const made = {
    v: pick([2, 2, 2, 3, 3, 3, 1]),
    serverId: pick(["srv_one", "srv_one", "srv_two", "srv_two", ""]),
    daemonPublicKeyB64: pick(["a-key", "a-key", "a-key", 7]),
    relay: { endpoint: "relay.example:443", ...(chance(0.5) && { useTls: pick([true, true, false, false, "yes"]) }), ...(chance(0.7) && { routeId: pick([ROUTE, ROUTE, ROUTE, "rt-short"]) }) },
    ...(chance(0.3) && { minimumSecurityMode: pick(["protected", "protected", "none"]) }),
  };
  const text = Buffer.from(JSON.stringify(made)).toString(chance(0.8) ? "base64url" : "base64");
  return `https://app/#offer=${chance(0.9) ? text : text.slice(0, -3)}`;
}
function relay() {
  const parts = [some(0.9, () => "key=a-key"), some(0.4, () => `ssl=${pick(["true", "no"])}`), some(0.3, () => `route=${pick([ROUTE, ROUTE, "rt-short"])}`), some(0.1, () => `route=${ROUTE}`), some(0.3, () => `security=${pick(["protected", "protected", "none"])}`), some(0.3, () => `password=${word()}`)];
  const uri = `${pick(["relay", "relay", "RELAY"])}://${some(0.1, () => "me@")}${pick(["relay", "relay", "[::1]", ""])}${some(0.9, () => `:${pick(["443", "443", "8080", "0"])}`)}/${pick(["srv_one", "srv_one", "srv_two", "srv%20two", "a%2Fb", "%zz", ""])}?${parts.filter(Boolean).join("&")}`;
  return chance(0.6) ? uri : `https://app/#connect=${encodeURIComponent(uri)}`;
}
const text = () => {
  const made = pick([address, address, address, address, relay, relay, offer, offer, host, port])();
  return some(0.1, () => pick([" ", "\n", "\u00a0", "\ufeff"])) + made + some(0.1, () => pick([" ", "\n", "\u0085"]));
};

/** Puts a text in the place of a part of another one, as an editor does. */
function changed(before) {
  if (chance(0.2)) return { text: text(), selection: null };
  const [one, two] = [random(), random()].map((share) => Math.round(share * before.length)).sort((a, b) => a - b);
  const [start, end] = chance(0.4) ? [0, before.length] : chance(0.5) ? [two, two] : [one, two];
  const inserted = chance(0.4) ? pick(["a", ":", "1", "/", "", "7"]) : text();
  return { text: before.slice(0, start) + inserted + before.slice(end), selection: chance(0.8) ? { start, end } : null };
}

function step(input) {
  const form = input.mode === "form";
  const edit = () => {
    const field = pick(["host", "host", "port"]);
    const { text, selection } = changed(input[field] ?? "");
    const allowSmartPaste = chance(0.9);
    const edited = original[field === "host" ? "editHost" : "editPort"](input, text, { allowSmartPaste, selection });
    return [{ act: field, text, literal: !allowSmartPaste, selection }, edited];
  };
  const others = {
    password: () => { const text = word(); return [{ act: "password", text }, original.editForm(input, { password: text })]; },
    tls: () => { const on = chance(0.5); return [{ act: "tls", on }, original.editForm(input, { useTls: on })]; },
    commit: () => [{ act: "commit" }, original.commitHost(input)],
    switch: () => { const mode = pick(["form", "uri"]); return [{ act: "switch", mode }, original.switchMode(input, mode)]; },
    uri: () => { const { text } = changed(input.uri ?? ""); return [{ act: "uri", text }, original.editUri(input, text)]; },
    ask: () => [{ act: "ask" }, original.promptForPassword(input)],
    answer: () => { const text = word(); return [{ act: "answer", text }, original.editPromptPassword(input, text)]; },
  };
  if (chance(form ? 0.6 : 0.05)) return edit();
  return others[pick(form ? ["password", "tls", "commit", "switch", "switch"] : ["switch", "uri", "uri", "uri", "ask", "ask", "answer", "answer"])]();
}

const LABELS = { hostRequired: "Host is required", invalidPort: "Port must be between 1 and 65535" };
function target(input) {
  try {
    return original.resolveConnection(input, LABELS);
  } catch (error) {
    return { error: error.message };
  }
}

for (let count = Number(values.stories); count > 0; ) {
  let input = original.openDirectConnection();
  const steps = [];
  for (let left = 2 + Math.floor(random() * 6); left > 0; left--) {
    const [act, next] = step(input);
    input = next;
    steps.push({ ...act, then: input, form: original.canSwitchToForm(input), target: target(input) });
  }
  const story = JSON.stringify(steps);
  // Chance can put together what looks like somebody's email address, which `private-details` refuses.
  if (/@[\w-]+\./.test(story)) continue;
  console.log(story);
  count--;
}
