// Writes down the reports that the original app makes of random hosts, for the tests of paseo-diagnostics. The report is
// in no package, so this needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-diagnostics.mjs <clone> [--stories 150] [--seed 1] > ../paseo-diagnostics/tests/original-reports.jsonl

import { createRequire, registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { playTheClock, randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "150" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parity = createRequire(new URL("../../parity/package.json", import.meta.url));
const offers = pathToFileURL(parity.resolve("@getpaseo/protocol/connection-offer")).href;
registerHooks({
  resolve(name, context, next) {
    if (name === "@getpaseo/protocol/connection-offer") return { url: offers, shortCircuit: true };
    return next(name, context);
  },
});
const original = await import(pathToFileURL(path.join(app, "diagnostics/app-diagnostic-report.ts")).href);
playTheClock();

const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];
const maybe = (share, make) => (chance(share) ? make() : null);
const letters = (count, from) => Array.from({ length: count }, () => pick(from)).join("");

const word = () => pick(["pw", "made up", "ü", "long-made-up-word", "a.b*c", " ", "\ufeff", "v1", "box"]);
const place = () => `${pick(["box", "box.example", "10.0.0.7", "[::1]"])}:${pick([1, 443, 7000])}`;
const route = () => `rt-${letters(pick([51, 52, 52, 52, 53]), "abcxyz234567")}`;
const TIME = "2026-01-02T03:04:05.678Z";

function connection() {
  const type = pick(["directTcp", "directTcp", "relay", "directSocket", "directPipe", "routed", "other"]);
  const at = place();
  switch (type) {
    case "directTcp": return { id: `direct:${at}`, type, endpoint: at, useTls: chance(0.5) };
    case "relay": return { id: `relay:${at}`, type, relayEndpoint: at, useTls: true, daemonPublicKeyB64: letters(12, "aBc+/9"), ...maybe(0.5, () => ({ routeId: route() })) };
    case "directSocket": return { id: "socket:/run/x.sock", type, path: "/run/x.sock" };
    case "directPipe": return { id: "pipe:\\\\.\\pipe\\x", type, path: "\\\\.\\pipe\\x" };
    default: return { id: `${type}-one`, type, originServerId: "srv_other" };
  }
}

function host() {
  const connections = Array.from({ length: 1 + Math.floor(random() * 3) }, connection);
  const profile = { serverId: `srv_${letters(3, "abc")}`, label: pick(["box", "My host", "ü"]), connections, ...maybe(0.5, () => ({ password: word() })) };
  const snapshot = maybe(0.85, () => {
    const active = maybe(0.8, () => pick(connections));
    const probe = () => pick([{ status: "pending", latencyMs: null }, { status: "unavailable", latencyMs: null }, { status: "available", latencyMs: pick([0.2, 0.5, 7.49, 12.5, 813.7]) }]);
    return {
      activeConnectionId: active?.id ?? null,
      activeConnection: active && { type: active.type },
      connectionStatus: pick(["connecting", "online", "offline", "error"]),
      lastOnlineAt: maybe(0.5, () => TIME),
      lastError: maybe(0.4, () => pick(["Transport error", `No answer from ${place()}`])),
      agentDirectoryStatus: pick(["idle", "initial_loading", "revalidating", "ready", "error_before_first_success", "error_after_ready"]),
      probes: connections.filter(() => chance(0.7)).map((one) => [one.id, probe()]),
    };
  });
  return { profile, snapshot };
}

const server = () => ({
  serverId: "srv_one",
  hostname: maybe(0.7, () => "box"),
  version: maybe(0.7, () => "0.22.4"),
  ...maybe(0.6, () => ({ desktopManaged: chance(0.5) })),
  ...maybe(0.8, () => ({ features: Object.fromEntries(["b", "a", "Z", "é", "aa"].filter(() => chance(0.6)).map((name) => [name, chance(0.7)])) })),
});

/** What a daemon could say, with much that looks like a secret or almost does. */
function said(hosts) {
  const kept = hosts.flatMap(({ profile }) => [profile.password ?? word(), ...profile.connections.flatMap((one) => Object.values(one).filter((value) => typeof value === "string"))]);
  const name = () => pick(["password", "Token", "SECRET", "authorization", "api_key", "api-key", "apikey", "daemonPublicKeyB64", "relayKey", "route", "routeId", "routeSecret", "secretB64Url", "key", "publicKey", "toKen", "tokens", "path"]);
  const quote = () => pick(["", "", '"', "'"]);
  const value = () => pick([word, route, place, () => pick(kept), () => "a,b}c", () => ""])();
  const piece = () => pick([
    () => pick(kept),
    word,
    route,
    () => `ü${route()}`,
    () => `${pick(["paseo://", "PASEO://", "http://"])}${letters(5, "ab?=&/")}`,
    () => `${pick(["preimage.v1.", "Grant.V1.", "xgrant.v1.", "grant.v2."])}${letters(6, "aB\"' ")}`,
    () => `${pick(["?", "&", ""])}${name()}=${value()}${pick(["", "&x=1"])}`,
    () => { const q = quote(); const v = quote(); return `${q}${name()}${q}${pick(["", " ", "\n", "\ufeff"])}${pick([":", "="])}${pick(["", " "])}${v}${value()}${v}`; },
  ])();
  return Array.from({ length: 3 + Math.floor(random() * 10) }, () => piece() + pick([" ", "\n", ", ", ""])).join("");
}

for (let count = Number(values.stories); count > 0; count--) {
  const hosts = Array.from({ length: Math.floor(random() * 3) }, host);
  const header = { appVersion: "0.22.4", platform: pick(["web", "ios"]), isDesktopApp: chance(0.5), hostCount: hosts.length };
  const info = maybe(0.8, server);
  const text = said(hosts);
  const parts = [
    original.formatAppDiagnosticHeader(header),
    ...hosts.map(({ profile, snapshot }) =>
      original.formatHostRuntimeSection({ host: profile, snapshot: snapshot && { ...snapshot, probeByConnectionId: new Map(snapshot.probes) } })),
    original.formatServerInfoSection(info),
    text,
  ];
  const time = /Collected at: (.*)/.exec(parts[0])[1];
  const report = original.redactAppDiagnosticReport(parts.join("\n\n"), hosts.map(({ profile }) => profile));
  console.log(JSON.stringify({ time, header, hosts, info, text, report }));
}
