// Builds all and measures what plugins cost here. It takes a few minutes the first time.
//
//   node tools/measure.mjs
//
// It needs Node 24, git, Rust with a C compiler, and a screen: it opens a few windows for about two minutes. It does not
// take over the mouse or the keyboard, but it replaces what is on the clipboard, because it tests pasting. It downloads the
// packages and the plugins. Outside of this folder it changes only `parity/node_modules`, Cargo's target folder, the caches
// of Cargo and npm, and the temporary folder. It uses no AI provider.

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

const here = path.resolve(import.meta.dirname, "..");
const parity = path.join(here, "../../parity");
const plugins = path.join(here, "plugins");

function run(command, args, cwd = here, quiet = true) {
  const { status, stdout, stderr, error } = spawnSync(command, args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", quiet ? "pipe" : "inherit"], maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(`${command} ${args.join(" ")} failed: ${error ?? stderr ?? ""}`);
  return stdout;
}

/** One folder of a repository, as it was at a tag. */
function fetchPlugin(name, repository, tag, folder) {
  const target = path.join(plugins, name);
  if (!existsSync(target)) {
    run("git", ["clone", "--quiet", "--depth", "1", "--filter=blob:none", "--sparse", "--branch", tag, `https://github.com/${repository}`, target]);
    run("git", ["sparse-checkout", "set", folder], target);
  }
  return path.join(target, folder);
}

console.log("Getting packages and plugins ...");
mkdirSync(plugins, { recursive: true });
if (!existsSync(path.join(parity, "node_modules"))) run("npm", ["ci", "--no-audit", "--no-fund"], parity);
if (!existsSync(path.join(here, "node_modules"))) run("npm", ["ci", "--omit=optional", "--legacy-peer-deps", "--no-audit", "--no-fund"]);
const examples = fetchPlugin("paseo", "getpaseo/paseo", "v0.22.4", "plugin-examples");
const skills = fetchPlugin("skills", "gpambrozio/paseo-plugins", "skills/v0.4.0", "skills");
const bundles = path.join(here, "bundles");
if (!existsSync(path.join(bundles, "skills.js"))) {
  const folders = ["composer-controls", "modal-ui", "timeline-items"].map((name) => path.join(examples, name));
  run("node", ["tools/fetch-bundles.mjs", parity, bundles, ...folders, skills]);
}
if (!existsSync(path.join(here, "js/dist/icons.json"))) run("node", ["tools/icons.mjs"]);
run("node", ["tools/build-runtime.mjs"]);

console.log("Building ...");
const build = run("cargo", ["build", "--release", "--message-format=json"], here, false);
const programs = {};
for (const line of build.split("\n").filter(Boolean)) {
  const { reason, executable, target } = JSON.parse(line);
  if (reason === "compiler-artifact" && executable) programs[target.name] = executable;
}
const size = (name) => {
  const stripped = path.join(tmpdir(), `${name}-stripped-${process.pid}`);
  run("strip", ["-o", stripped, programs[name]]);
  const { size } = statSync(stripped);
  rmSync(stripped);
  return size / 1e6;
};
const [plain, whole] = [size("plain"), size("plugin-screens")];
console.log(`\nPROGRAM, release build without symbols\n  ${plain.toFixed(1)} MB without plugins, ${whole.toFixed(1)} MB with them: ${(whole - plain).toFixed(1)} MB more`);
const scripts = ["runtime.js", "icons.json"].map((file) => `${file} ${(readFileSync(path.join(here, "js/dist", file)).length / 1e6).toFixed(2)} MB`);
console.log(`  of that ${scripts.join(", ")}`);

const { status } = spawnSync(programs.measure, ["measure/probe.js", bundles, "steps/skills-answers.json"], { cwd: here, stdio: ["ignore", "inherit", "ignore"] });
process.exit(status ?? 1);
