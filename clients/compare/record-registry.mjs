// Writes down how the original app reads, extends and writes back random lists of kept hosts, for the
// tests of paseo-hosts. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-registry.mjs <clone> [--stories 300] [--seed 1] > ../paseo-hosts/tests/original-registry.jsonl

import { createRequire, registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parity = createRequire(new URL("../../parity/package.json", import.meta.url));
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@getpaseo/protocol/")) return { url: pathToFileURL(parity.resolve(name)).href, shortCircuit: true };
    if (name === "zod") return { url: pathToFileURL(protocol.resolve(name)).href, shortCircuit: true };
    if (name.startsWith("@/")) return { url: pathToFileURL(path.join(app, `${name.slice(2)}.ts`)).href, shortCircuit: true };
    return next(name, context);
  },
});
const original = await import(pathToFileURL(path.join(app, "types/host-connection.ts")).href);

const { HostConfirmations } = await import(pathToFileURL(path.join(app, "runtime/host-confirmation.ts")).href);

/** What the app asks before it follows a pairing link, or nothing. */
function asks(offer, hosts) {
  const confirmations = new HostConfirmations();
  confirmations.confirmLink(offer, hosts);
  return confirmations.getPending();
}

const NOW = "2026-12-25T09:00:00.000Z";
// A host without a time gets the time of the reading.
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...given) {
    super(...(given.length ? given : [NOW]));
  }
};

const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];
const maybe = (share, name, make) => (chance(share) ? { [name]: make() } : {});

const serverId = () => pick(["srv_one", "srv_two", "srv_three"]);
const endpoint = () => pick(["box:6767", "box:6767", "box:443", "127.0.0.1:6767", "0.0.0.0:80", "[::1]:6767", "[::]:6767", "[fe80::1]:6767", "::1:6767"]);
const badEndpoint = () => pick(["box", "box:0", "box:65536", " box:6767 ", "box:00080", "[::1]", ":6767", "[]:1", "a b:1"]);
const time = () => pick(["2026-01-02T03:04:05.678Z", "2025-01-02T03:04:05+09:00", "2025-06-07T08:09Z"]);
const badTime = () => pick(["yesterday", "2025-02-29T00:00:00Z", "2026-01-02T03:04:05", null]);
const odd = (good, bad) => (chance(0.93) ? good() : bad());
const password = () => pick(["pw", "other", "", " a b "]);

const key = () => pick(["KEYONEabcdefghijklmnopqrstuvwxyz0123456789A=", "KEYONEabcdefghijklmnopqrstuvwxyz0123456789A=", "short+key/="]);
const route = () => `rt-${pick(["a", "b2"]).repeat(52).slice(0, 52)}`;
const relayEndpoint = () => pick(["relay:443", "relay:443", "relay:8080", "[::1]:443"]);
const relay = () => ({
  ...maybe(0.8, "id", () => pick(["relay:relay:443", "relay:wss:relay:443", "old"])),
  type: "relay",
  relayEndpoint: odd(relayEndpoint, badEndpoint),
  ...maybe(0.8, "useTls", () => chance(0.7)),
  daemonPublicKeyB64: odd(key, () => pick(["", " ", ` ${key()} `, 7])),
  ...maybe(0.3, "routeId", () => odd(route, () => "rt-1")),
  ...maybe(0.3, "minimumSecurityMode", () => odd(() => "protected", () => pick(["newer", null]))),
});

function connection() {
  if (chance(0.4)) return relay();
  if (chance(0.12)) return pick([{ type: "newer", where: "there" }, { type: "directTcp", endpoint: "box:1", newer: 1 }, { type: "directTcp" }, "text", null]);
  return { ...maybe(0.8, "id", () => pick(["direct:box:6767", "old"])), type: "directTcp", endpoint: odd(endpoint, badEndpoint), ...maybe(0.6, "useTls", () => chance(0.4)), ...maybe(0.15, "password", password) };
}
const appearance = () => ({
  color: odd(() => pick(["none", "violet", "blue"]), () => "white"),
  ...maybe(0.4, "icon", () => pick(["laptop", " newer ", " ", null])),
  badgeDisplay: odd(() => pick(["name", "icon", "hidden", null]), () => "all"),
});
const host = () => ({
  serverId: odd(() => pick([serverId(), ` ${serverId()} `]), () => pick(["", " ", 7])),
  ...maybe(0.4, "password", password),
  ...maybe(0.7, "label", () => odd(() => pick(["Box", " Box ", "", "srv_one", "srv_two"]), () => null)),
  ...maybe(0.5, "appearance", appearance),
  ...maybe(0.8, "lifecycle", () => odd(() => ({}), () => ({ newer: 1 }))),
  connections: Array.from({ length: odd(() => pick([1, 1, 2, 3]), () => 0) }, connection),
  ...maybe(0.7, "preferredConnectionId", () => pick(["direct:box:6767", "relay:wss:relay:443", "direct:localhost:6767", "gone", null])),
  ...maybe(0.8, "createdAt", () => odd(time, badTime)),
  ...maybe(0.8, "updatedAt", () => odd(time, badTime)),
  ...maybe(0.04, "newer", () => true),
});

for (let count = Number(values.stories); count > 0; count--) {
  const made = Array.from({ length: Math.floor(random() * 4) }, () => (chance(0.05) ? pick([1, null, "text"]) : host()));
  // The app never keeps one daemon twice.
  const id = (entry) => String(entry?.serverId).trim();
  const kept = made.filter((entry, place) => !entry?.serverId || made.findIndex((other) => id(other) === id(entry)) === place);
  const read = original.readHostRegistry(kept);
  let { hosts } = read;
  const written = () => original.writeHostRegistry(hosts, read.unreadable);
  const story = { kept, read: written(), steps: [] };
  for (let left = 1 + Math.floor(random() * 4); left > 0; left--) {
    const at = pick(["box:6767", "box:443", "localhost:6767", "127.0.0.1:6767", "[fe80::1]:6767"]);
    const step = {
      serverId: serverId(),
      ...maybe(0.7, "label", () => pick(["box", " mac ", " ", ""])),
      ...maybe(0.4, "password", () => pick(["pw", "new"])),
      endpoint: at,
      useTls: chance(0.3),
      now: `2026-12-25T10:0${left}:00.000Z`,
    };
    const { endpoint, useTls, ...rest } = step;
    let connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint, useTls };
    if (chance(0.5)) {
      const relay = { endpoint: relayEndpoint(), ...maybe(0.7, "useTls", () => chance(0.6)) };
      const offer = { v: 2, serverId: step.serverId, daemonPublicKeyB64: key(), relay, ...maybe(0.3, "minimumSecurityMode", () => "protected") };
      if (chance(0.3)) Object.assign(offer, { v: 3, relay: { ...relay, routeId: route() } });
      step.offer = offer;
      step.asks = asks(offer, hosts);
      connection = original.relayConnectionFromOffer(offer);
    }
    ({ profiles: hosts } = original.upsertHostConnectionInProfiles({ ...rest, profiles: hosts, connection }));
    story.steps.push({ ...step, then: written() });
  }
  console.log(JSON.stringify(story));
}
