#!/usr/bin/env node
// Builds the program that runs Chromium, and puts Chromium's files beside it. For Linux so far.
//
//   node browser/build.mjs
//   --into <folder>    put it there and not in browser/target/paseo-browser-host
//   --test             also run its tests, which start the real Chromium
//   --apparmor         only print the file that Ubuntu needs in /etc/apparmor.d to allow its sandbox

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream, createWriteStream, existsSync, readdirSync } from "node:fs";
import { chmod, copyFile, cp, mkdir, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { parseArgs } from "node:util";

const TARGET = path.join(import.meta.dirname, "target");
const PROGRAM = "paseo-browser-host";

/** CEF, which is Chromium as a library, built by its own project. New ones come out about every week. */
const CEF = {
  version: "156.0.35+gee5e2fa+chromium-156.0.8078.149",
  // The `cef` crate takes no newer one than the one it was made for, though CEF keeps later ones of a major version
  // compatible. So it is told this number.
  crate: "156.0.31",
  linux: {
    x64: { name: "linux64", sha256: "97cfc0203daef493db706a177155d45ff086f6f34c6cf7dda9869c11f8cae663" },
    arm64: { name: "linuxarm64", sha256: "0b846011517d8e712add0ecb2b5642c8bc23e10c0885c45eca78819a58e2a575" },
  },
};

const run = (command, args, options) => execFileSync(command, args, { stdio: "inherit", ...options });

async function sha256(file) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(file), hash);
  return hash.digest("hex");
}

async function download({ name, sha256: expected }) {
  const file = `cef_binary_${CEF.version}_${name}_minimal.tar.xz`;
  const archive = path.join(TARGET, file);
  if (!existsSync(archive)) {
    console.log(`Downloading ${file}`);
    const answer = await fetch(`https://cef-builds.spotifycdn.com/${encodeURIComponent(file)}`);
    if (!answer.ok) throw new Error(`The download failed with ${answer.status}.`);
    await mkdir(TARGET, { recursive: true });
    await pipeline(Readable.fromWeb(answer.body), createWriteStream(`${archive}.part`));
    await rename(`${archive}.part`, archive);
  }
  const found = await sha256(archive);
  if (found !== expected) {
    await rm(archive);
    throw new Error(`${file} is not the expected one: its SHA-256 is ${found}. It was removed.`);
  }
  return archive;
}

/** Gives the folder with CEF as the `cef` crate wants it: the libraries and the headers in one place. */
async function unpack(platform) {
  const folder = path.join(TARGET, `cef-${CEF.version}-${platform.name}`);
  if (existsSync(folder)) return folder;
  const archive = await download(platform);
  const fresh = `${folder}.part`;
  await rm(fresh, { recursive: true, force: true });
  await mkdir(fresh, { recursive: true });
  run("tar", ["-xJf", archive, "-C", fresh, "--strip-components=1"]);
  for (const part of ["Release", "Resources"]) {
    for (const file of readdirSync(path.join(fresh, part))) await rename(path.join(fresh, part, file), path.join(fresh, file));
    await rm(path.join(fresh, part), { recursive: true });
  }
  // The debugging symbols are four fifths of it, and the crate copies it around.
  run("strip", ["--strip-unneeded", path.join(fresh, "libcef.so")]);
  await writeFile(path.join(fresh, "archive.json"), JSON.stringify({ type: "minimal", name: `cef_binary_${CEF.crate}`, sha1: "" }));
  await rename(fresh, folder);
  await rm(archive);
  return folder;
}

/** What Chromium needs to run, and whose work is in it. The helper for old kernels, which would need root, stays out. */
const isNeeded = (file) => /\.(so(\.\d+)?|pak|dat|bin)$|^(locales|vk_swiftshader_icd\.json|CREDITS\.html)$/.test(file);

async function assemble(cef, folder) {
  await mkdir(folder, { recursive: true });
  for (const file of readdirSync(cef).filter(isNeeded)) {
    // A program that still runs keeps its old file this way.
    await rm(path.join(folder, file), { recursive: true, force: true });
    await cp(path.join(cef, file), path.join(folder, file), { recursive: true });
  }
  await copyFile(path.join(cef, "LICENSE.txt"), path.join(folder, "CEF-LICENSE.txt"));
  const program = path.join(folder, PROGRAM);
  await rm(program, { force: true });
  await copyFile(path.join(TARGET, "release", PROGRAM), program);
  await chmod(program, 0o755);
  return program;
}

const appArmor = (program) => `abi <abi/4.0>,
include <tunables/global>

profile ${PROGRAM} "${program}" flags=(unconfined) {
  userns,
}
`;

async function main() {
  const { values: options } = parseArgs({
    options: {
      into: { type: "string", default: path.join(TARGET, PROGRAM) },
      test: { type: "boolean", default: false },
      apparmor: { type: "boolean", default: false },
    },
  });
  const folder = path.resolve(options.into);
  if (options.apparmor) {
    process.stdout.write(appArmor(path.join(folder, PROGRAM)));
    return;
  }
  const platform = CEF[process.platform]?.[process.arch];
  if (!platform) throw new Error(`There is no way yet to build it for ${process.platform} on ${process.arch}.`);
  const cef = await unpack(platform);
  const cargo = (args, cwd = import.meta.dirname) =>
    run("cargo", args, {
      cwd,
      env: { ...process.env, CEF_PATH: cef, CARGO_TARGET_DIR: TARGET, PASEO_BROWSER_HOST: path.join(folder, PROGRAM) },
    });
  cargo(["build", "--locked", "--release"]);
  console.log(`Built ${await assemble(cef, folder)}`);
  // Each test starts a Chromium of its own.
  if (options.test) {
    cargo(["test", "--locked", "--release", "--", "--test-threads=4"]);
    const clients = path.join(import.meta.dirname, "..", "clients");
    cargo(["test", "--locked", "-p", "paseo-browser-program", "--test", "real", "--", "--ignored"], clients);
  }
}

try {
  await main();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
