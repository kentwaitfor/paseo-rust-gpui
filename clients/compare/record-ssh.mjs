// Writes down how the original app reads random texts for "Remote SSH" and random kept connections of
// that kind, and what it gives to `ssh`, for the tests of paseo-hosts and paseo-client. That code is
// in no package, so this needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-ssh.mjs <clone> [--stories 400] [--seed 1] > ../paseo-hosts/tests/original-ssh.jsonl

import { createRequire, registerHooks } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "400" }, seed: { type: "string", default: "1" } },
});
const packages = path.join(path.resolve(positionals[0]), "packages");
const app = path.join(packages, "app/src");
const parity = createRequire(new URL("../../parity/package.json", import.meta.url));
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
const file = (...parts) => pathToFileURL(path.join(...parts)).href;
const zod = pathToFileURL(protocol.resolve("zod")).href;
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@getpaseo/protocol/")) return { url: file(packages, "protocol/src", `${name.slice(19)}.ts`), shortCircuit: true };
    if (name === "zod") return { url: zod, shortCircuit: true };
    if (name.startsWith("@/")) return { url: file(app, `${name.slice(2)}.ts`), shortCircuit: true };
    if (name.startsWith(".") && name.endsWith(".js") && context.parentURL?.startsWith(file(packages))) return next(name.replace(/js$/, "ts"), context);
    return next(name, context);
  },
});
const { parseSshTransportUri, buildSshTunnelArgs } = await import(file(packages, "protocol/src/ssh-transport.ts"));
const hosts = await import(file(app, "types/host-connection.ts"));

const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];
const some = (share, make) => (chance(share) ? make() : "");

const machine = () => pick(["box", "Box.Example", "192.168.1.2", "[fe80::1]", "[::1]", "", "-box", "b%20x", "b x", "ä.example", "a_b"]);
const user = () => pick(["me", "first.last%2Bci", "me+you", "-me", "a%20b", "%", "%zz", "me:", "me:pw", "@", "ä"]);
const port = () => pick(["22", "2222", "0", "65535", "65536", "", "x", "00022"]);
const daemonPort = () => pick(["6767", "7777", "0", "65536", "", "+7000", "7e3", "7000.0", "7000.5", "%207000%20", "x", "-1"]);
const query = () => pick([`?daemonPort=${daemonPort()}`, `?daemonPort=${daemonPort()}`, `?daemonPort=1&daemonPort=2`, "?", "?other=1", "?daemonport=1"]);

function text() {
  const scheme = pick(["ssh://", "ssh://", "ssh://", "ssh://", "ssh://", "SSH://", "http://", "ssh:", ""]);
  const parts = [scheme, some(0.5, () => `${user()}@`), machine(), some(0.4, () => `:${port()}`), some(0.15, () => pick(["/", "/a", "//"])), some(0.5, query), some(0.1, () => pick(["#", "#a"]))];
  return some(0.1, () => " ") + parts.join("") + some(0.1, () => "\n");
}

function connection() {
  const number = () => pick([22, 6767, 7777, 0, 65535, 65536, 1.5, -1, "22", null]);
  return {
    ...(chance(0.7) ? { id: "old" } : {}),
    type: "remoteSsh",
    host: pick(["box", " me@box ", "me@fe80::1", "a+b@box", "-box", "a b", "", "ä@box", 7]),
    ...(chance(0.4) ? { sshPort: number() } : {}),
    ...(chance(0.5) ? { daemonPort: number() } : {}),
    ...(chance(0.05) ? { newer: 1 } : {}),
  };
}

function read(typed) {
  try {
    const target = parseSshTransportUri(typed.trim());
    return { connection: hosts.createRemoteSshHostConnection(target), args: buildSshTunnelArgs(target) };
  } catch {
    return null;
  }
}

for (let count = Number(values.stories); count > 0; count--) {
  const typed = text();
  const time = "2026-12-25T09:00:00.000Z";
  const kept = [{ serverId: "srv_one", connections: [{ type: "directTcp", endpoint: "box:1" }, connection()], createdAt: time, updatedAt: time }];
  const { hosts: known, unreadable } = hosts.readHostRegistry(kept);
  console.log(JSON.stringify({ typed, read: read(typed), kept, written: hosts.writeHostRegistry(known, unreadable) }));
}
