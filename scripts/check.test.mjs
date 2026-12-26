import assert from "node:assert/strict";
import test from "node:test";
import { CHECKS_IN_ORDER, cachesOf, choose, crateOptions } from "./check.mjs";

const all = (changed, options) => choose(changed, { system: "linux", ...options }).map(({ name }) => name);
const ALWAYS = ["private-details", "upstream-map"];
/** Without the checks that every change calls for. */
const names = (changed, options) => all(changed, options).filter((name) => !ALWAYS.includes(name));
const CLIENT = ["client-format", "client-lint", "client-test", "client-original"];

test("every change is searched for private details and for files without a place in the map", () => {
  assert.deepEqual(all(["docs/port-plan.md"]), ALWAYS);
  assert.ok(ALWAYS.every((name) => all(["crates/daemon/src/main.rs"]).includes(name)));
});

test("documents need no other check", () => {
  assert.deepEqual(names(["docs/port-plan.md", "README.md", "parity/README.md"]), []);
});

test("a decision record is checked for its form", () => {
  assert.deepEqual(names(["docs/adr/2026-12-24-keep-it-simple.md"]), ["decisions"]);
});

test("saved pictures and speed results need no other check", () => {
  assert.deepEqual(names(["parity/screens/a.png", "parity/speed/a.json"]), []);
});

test("a crate outside the protocol leaves wire-schema and the other checks of parity alone", () => {
  assert.deepEqual(names(["crates/daemon/src/main.rs"]), ["format", "lint", "test", "daemon-random"]);
});

test("the protocol crate and the lock file also call for wire-schema", () => {
  const expected = ["format", "lint", "test", "wire-schema", "daemon-random"];
  assert.deepEqual(names(["crates/paseo-protocol/src/lib.rs"]), [...expected, ...CLIENT]);
  assert.ok(CLIENT.every((name) => names(["crates/paseo-screen/src/lib.rs"]).includes(name)));
  assert.deepEqual(names(["Cargo.lock"]), expected);
});

test("the clients have checks of their own", () => {
  assert.deepEqual(names(["clients/paseo-client/src/lib.rs"]), CLIENT);
  assert.deepEqual(names(["clients/Cargo.lock"]), CLIENT);
  assert.ok(names(["parity/package.json"]).includes("client-original"));
});

test("the program with Chromium has checks of its own, and shares its messages with the clients", () => {
  const browser = ["browser-format", "browser-lint"];
  assert.deepEqual(names(["browser/host/src/main.rs"]), browser);
  for (const shared of ["link", "surfaces"]) {
    assert.deepEqual(names([`clients/paseo-browser-${shared}/src/lib.rs`]), [...CLIENT, ...browser]);
  }
});

test("Chromium runs only when it is asked for by name", () => {
  assert.ok(!names(null).includes("browser-test"));
  assert.deepEqual(names(null, { only: ["browser-test"] }), ["browser-test"]);
});

test("new recordings test the crates and the comparison tool", () => {
  const changed = ["parity/captures/paseo-0.22.4/01-connect/expected.json"];
  assert.deepEqual(names(changed), ["test", "comparison-tool", "original-daemon"]);
  assert.deepEqual(crateOptions(changed, []), ["--workspace"]);
});

test("the comparison tool is tested on Linux only", () => {
  assert.deepEqual(names(["parity/src/rules.ts"], { system: "darwin" }), ["original-daemon", "daemon-random"]);
});

test("the stand-ins of the daemon tests call for the made-up actions, and the tests do not", () => {
  assert.deepEqual(names(["parity/daemon-tests/stand-ins/codex.ts"]), ["daemon-random"]);
  assert.deepEqual(names(["parity/daemon-tests/tests/agent-basics.e2e.test.ts"]), []);
});

test("a change to the checks runs everything that exists", () => {
  assert.deepEqual(names([".github/workflows/checks.yml"]), names(null));
  assert.deepEqual(names(["scripts/check.mjs"], { exists: (name) => name.startsWith("scripts/") }), ["check-script"]);
});

test("only the named checks run", () => {
  assert.deepEqual(names(null, { only: ["test"] }), ["test"]);
});

test("a crate brings along everything that depends on it", () => {
  const packages = [
    { name: "protocol", folder: "crates/protocol", uses: [] },
    { name: "core", folder: "crates/core", uses: ["protocol"] },
    { name: "daemon", folder: "crates/daemon", uses: ["core"] },
    { name: "ui", folder: "crates/ui", uses: [] },
  ];
  assert.deepEqual(crateOptions(["crates/core/src/lib.rs"], packages), ["-p", "core", "-p", "daemon"]);
  assert.deepEqual(crateOptions(["crates/ui/src/lib.rs"], packages), ["-p", "ui"]);
  assert.deepEqual(crateOptions(["crates/gone/src/lib.rs"], packages), ["--workspace"]);
  assert.deepEqual(crateOptions(["Cargo.lock"], packages), ["--workspace"]);
  assert.deepEqual(crateOptions(null, []), ["--workspace"]);
});

test("a seed adds to the fixed messages of wire-schema and does not replace them", () => {
  const compares = (seed) =>
    CHECKS_IN_ORDER.find(({ name }) => name === "wire-schema")
      .commands({ seed })
      .filter((command) => command.includes("compare"));
  assert.deepEqual(compares(undefined), [["npm", "run", "compare"]]);
  assert.deepEqual(compares("41"), [["npm", "run", "compare"], ["npm", "run", "compare", "--", "--seed", "41"]]);
});

test("on GitHub every check that builds the clients first gets the libraries that GPUI needs", { skip: process.platform !== "linux" }, () => {
  const before = process.env.GITHUB_ACTIONS;
  process.env.GITHUB_ACTIONS = "true";
  try {
    for (const name of ["client-lint", "client-original"]) {
      const { commands } = CHECKS_IN_ORDER.find((check) => check.name === name);
      assert.match(commands({}).at(0).at(-1), /libfontconfig-dev/, name);
    }
  } finally {
    if (before === undefined) delete process.env.GITHUB_ACTIONS;
    else process.env.GITHUB_ACTIONS = before;
  }
});

test("a run loads only the build caches that its checks can use", () => {
  const caches = (changed) => cachesOf(choose(changed, { system: "linux" })).join(" ");
  assert.equal(caches(["docs/port-plan.md"]), "");
  assert.equal(caches(["crates/paseo-daemon/src/main.rs"]), "daemon npm");
  assert.equal(caches(["clients/paseo-ui/src/lib.rs"]), "clients npm");
  assert.equal(caches(["parity/src/rules.ts"]), "daemon npm");
  assert.equal(caches(null), "clients daemon npm");
});

test("every check that compiles or installs says which build cache it can use", () => {
  const none = CHECKS_IN_ORDER.filter(({ caches }) => !caches).map(({ name }) => name);
  assert.deepEqual(none, ["check-script", "private-details", "decisions", "upstream-map", "format", "client-format", "browser-format", "browser-lint", "browser-test"]);
});
