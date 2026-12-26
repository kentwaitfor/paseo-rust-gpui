import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { dropOwn } from "./drop-own-builds.mjs";

test("only the libraries of others stay, for each system", (t) => {
  const target = mkdtempSync(path.join(os.tmpdir(), "paseo-target-"));
  t.after(() => rmSync(target, { recursive: true, force: true }));
  const kept = [
    ".rustc_info.json",
    "CACHEDIR.TAG",
    "debug/build/gpui/1f/out/libgpui.rlib",
    "debug/build/gpui/1f/fingerprint/lib-gpui",
    "wasm32-unknown-unknown/debug/build/serde/2a/out/libserde.rmeta",
  ];
  const dropped = [
    "debug/build/paseo-ui/3b/out/libpaseo_ui.rlib",
    "debug/incremental/paseo_ui-1/s-1/query-cache.bin",
    "debug/paseo-app",
    "debug/examples/look",
    "wasm32-unknown-unknown/debug/build/paseo-ui/4c/out/libpaseo_ui.rmeta",
    "tmp/a-test/file",
  ];
  for (const file of [...kept, ...dropped]) {
    mkdirSync(path.join(target, path.dirname(file)), { recursive: true });
    writeFileSync(path.join(target, file), "");
  }
  dropOwn(target, new Set(["paseo-ui", "paseo-app"]));
  assert.deepEqual([...kept, ...dropped].filter((file) => existsSync(path.join(target, file))), kept);
});
