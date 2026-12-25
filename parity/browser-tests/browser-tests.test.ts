import assert from "node:assert/strict";
import test from "node:test";
import { change } from "./prepare.ts";
import { compare, read, type Outcome } from "./results.ts";
import { filesOf, laterTests } from "./scope.ts";

const outcome = (status: Outcome["status"]): Outcome => ({ status, why: [] });

test("a failure counts only if the original passes and the phase has come", () => {
  const original = new Map([["a", outcome("passed")], ["b", outcome("failed")], ["c", outcome("passed")], ["d", outcome("passed")], ["e", outcome("passed")]]);
  const daemon = new Map([["a", outcome("failed")], ["b", outcome("failed")], ["c", outcome("failed")], ["d", outcome("passed")]]);
  const verdict = compare(original, daemon, new Map([["c", 7], ["a", 3]]), 3);
  assert.deepEqual(verdict, { failed: ["a", "e"], both: ["b"], later: ["c"] });
});

test("a test that never started has failed", () => {
  const spec = (title: string, status: string, results: object[]) => ({ title, tests: [{ status, results }] });
  const specs = [spec("one", "expected", [{}]), spec("two", "skipped", []), spec("three", "unexpected", []), spec("four", "unexpected", [{ error: { message: "\x1b[31mno\x1b[39m\n\nat" } }])];
  const results = read({ errors: [], suites: [{ file: "x/y.spec.ts", suites: [{ file: "x/y.spec.ts", specs }] }] });
  assert.deepEqual([...results.values()].map(({ status }) => status), ["passed", "skipped", "failed", "failed"]);
  assert.deepEqual(results.get("y > four")?.why, ["no", "at"]);
});

test("Paseo's helper is changed once", () => {
  const helper = `a path.resolve(__dirname, "../../../../cli/dist/index.js"), b const spawned = useBuiltSupervisor c  const serverDir = publishedPackageRoot d`;
  const changed = change(helper);
  assert.notEqual(changed, helper);
  assert.equal(change(changed), changed);
  assert.throws(() => change("something else"));
});

test("the scope list names the files of a phase", () => {
  assert.ok(filesOf(3).includes("sidebar-collapsed-peek"));
  assert.ok(!filesOf(2).includes("sidebar-collapsed-peek"));
  assert.ok([...laterTests().values()].every((phase) => phase > 1));
});
