#!/usr/bin/env node
// Leaves only the libraries of others in the build folders, before GitHub keeps them. Cargo compiles our own crates again
// after every checkout, because all files are new then, so keeping them only makes the caches large.
//
//   node scripts/drop-own-builds.mjs

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, rmSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const ROOT = path.resolve(import.meta.dirname, "..");

/**
 * Cleans one of Cargo's `target` folders. `own` are the names of our crates. Everything goes but Cargo's notes about
 * the compiler and, for each system and profile, the folder `build` without our crates.
 */
export function dropOwn(target, own) {
  const remove = (...parts) => rmSync(path.join(target, ...parts), { recursive: true, force: true });
  const folders = (...parts) =>
    readdirSync(path.join(target, ...parts), { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map(({ name }) => name);
  const clean = (...profile) => {
    for (const name of readdirSync(path.join(target, ...profile))) if (name !== "build") remove(...profile, name);
    for (const name of folders(...profile, "build")) if (own.has(name)) remove(...profile, "build", name);
  };
  const isProfile = (...parts) => existsSync(path.join(target, ...parts, "build"));
  for (const name of folders()) {
    if (isProfile(name)) clean(name);
    else {
      // The folder of another system, such as the browser, or one that holds nothing to keep.
      const profiles = folders(name).filter((profile) => isProfile(name, profile));
      if (profiles.length === 0) remove(name);
      for (const profile of profiles) clean(name, profile);
    }
  }
}

function crates(folder) {
  const args = ["metadata", "--no-deps", "--format-version", "1", "--locked", "--manifest-path", path.join(ROOT, folder, "Cargo.toml")];
  const { status, stdout, stderr } = spawnSync("cargo", args, { encoding: "utf8", maxBuffer: 2 ** 28 });
  if (status !== 0) throw new Error(stderr || "cargo metadata failed");
  return JSON.parse(stdout).packages.map(({ name }) => name);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  if (!process.env.GITHUB_ACTIONS) throw new Error("This is for GitHub's machines. It would delete your builds.");
  const own = new Set([".", "clients"].flatMap(crates));
  for (const target of ["target", "clients/target"]) {
    if (existsSync(path.join(ROOT, target))) dropOwn(path.join(ROOT, target), own);
  }
}
