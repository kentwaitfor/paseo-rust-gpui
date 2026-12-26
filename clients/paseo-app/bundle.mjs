// Builds the app for a browser or the iOS simulator, and says where it is.
//
//   node bundle.mjs web              needs wasm-bindgen-cli in the version of Cargo.lock
//   node bundle.mjs ios-simulator    needs Xcode
//   --release                        smaller and faster, but slow to build

import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";

const TARGETS = { web: "wasm32-unknown-unknown", "ios-simulator": "aarch64-apple-ios-sim" };

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { release: { type: "boolean", default: false } },
});
const target = TARGETS[positionals[0]];
if (!target) throw new Error("Usage: node bundle.mjs <web|ios-simulator> [--release]");

const here = import.meta.dirname;
const profile = values.release ? "release" : "debug";
const run = (command, args) => {
  const { status, error } = spawnSync(command, args, {
    cwd: here,
    stdio: ["ignore", 2, 2],
    env: { ...process.env, IPHONEOS_DEPLOYMENT_TARGET: "15.0" },
  });
  if (status !== 0) throw error ?? new Error(`${command} ended with ${status}`);
};

const targets = path.resolve(process.env.CARGO_TARGET_DIR ?? path.join(here, "../target"));
const built = path.join(targets, target, profile);
const release = values.release ? ["--release"] : [];
run("cargo", ["build", "--locked", "--target", target, "--target-dir", targets, ...release]);

const web = positionals[0] === "web";
const bundle = path.join(targets, "bundle", profile, web ? "web" : "Paseo.app");
mkdirSync(bundle, { recursive: true });
if (web) {
  const program = path.join(built, "paseo-app.wasm");
  run("wasm-bindgen", ["--target", "web", "--no-typescript", "--out-name", "paseo", "--out-dir", bundle, program]);
  // Diagrams are a program of their own, so that the app starts without them.
  const small = values.release ? ["--profile", "small"] : [];
  run("cargo", ["build", "--locked", "-p", "paseo-mermaid-web", "--target", target, "--target-dir", targets, ...small]);
  const diagrams = path.join(targets, target, values.release ? "small" : "debug", "paseo_mermaid_web.wasm");
  run("wasm-bindgen", ["--target", "web", "--no-typescript", "--out-name", "mermaid", "--out-dir", bundle, diagrams]);
  copyFileSync(path.join(here, "web/index.html"), path.join(bundle, "index.html"));
} else {
  copyFileSync(path.join(built, "paseo-app"), path.join(bundle, "paseo-app"));
  copyFileSync(path.join(here, "ios/Info.plist"), path.join(bundle, "Info.plist"));
  run("codesign", ["--force", "--sign", "-", bundle]);
}
console.log(bundle);
