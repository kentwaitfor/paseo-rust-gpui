#!/usr/bin/env node
// Tells which part of ours belongs to which part of Paseo, and checks that no file is forgotten.
// docs/upstream/README.md describes the map.
//
//   node scripts/upstream-map.mjs                      check the map
//   node scripts/upstream-map.mjs look-up <paths>      name the part of these files of Paseo, and our folders for it
//   ... | node scripts/upstream-map.mjs look-up        the same for one path on each line
//   ... | node scripts/upstream-map.mjs list           make paseo-files.txt from the names of all of Paseo's files

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const ROOT = path.resolve(import.meta.dirname, "..");
export const MAP = "docs/upstream/map.txt";
export const LIST = "docs/upstream/paseo-files.txt";
export const COPIES = "docs/upstream/exact-copies.tsv";
const LEFT_OUT = "Left out";
const ONLY_OURS = "Only ours";
const AREAS = ["Daemon", "Shared", "App", "Later", LEFT_OUT, ONLY_OURS];

/**
 * Reads the map. Each rule is a file, a folder with "/" at its end, or the start of a name with "*" at its end.
 * "coming" is "ours" for what is not here yet. Such a line may fit nothing, so that work under way can come in any order.
 * `faults` are the lines that say nothing clear.
 */
export function readMap(text) {
  const parts = [];
  const faults = [];
  const seen = new Set();
  let area;
  let part;
  for (const [index, line] of text.split("\n").entries()) {
    const fault = (what) => faults.push(`${MAP}:${index + 1}: ${what}`);
    if (!line.trim()) continue;
    const [, word, rest] = /^(\S+)\s+(.*\S)\s*$/.exec(line) ?? [];
    if (word === "##") {
      area = rest;
      part = undefined;
      if (!AREAS.includes(area)) fault(`there is no area "${area}". There are: ${AREAS.join(", ")}`);
    } else if (word === "###") {
      if (parts.some(({ title }) => title === rest)) fault(`a second part has the title "${rest}"`);
      part = { area, title: rest, paseo: [], ours: [], notes: [] };
      parts.push(part);
    } else if (!part || !["paseo", "ours", "coming", "note"].includes(word)) {
      fault('a line starts with "##", "###", "paseo", "ours", "coming" or "note", and the last four stand below a "###"');
    } else if (word === "note") {
      part.notes.push(rest);
    } else {
      const side = word === "paseo" ? "paseo" : "ours";
      const key = `${side} ${rest}`;
      if (seen.has(key)) fault(`"${key}" is there twice`);
      else if (/\*.|\/\*$|^\*/.test(rest)) fault('"*" can only end the start of a name. For all of a folder, end with "/"');
      else part[side].push({ rule: rest, line: index + 1, coming: word === "coming" });
      seen.add(key);
    }
  }
  return { parts, faults };
}

/** Whether a rule fits a path. */
export function fits(rule, file) {
  if (rule.endsWith("*")) return file.startsWith(rule.slice(0, -1));
  return rule.endsWith("/") ? file.startsWith(rule) : file === rule;
}

/**
 * Finds the rule that decides about a path. All rules that fit a path are beginnings of it, so the longest one
 * is the most exact, and the order of the lines means nothing.
 */
export function finder(parts, side) {
  const rules = parts.flatMap((part) => part[side].map((entry) => ({ part, ...entry })));
  // "a.ts" and "a.ts*" fit "a.ts" equally far. The one without "*" is more exact.
  const reach = ({ rule }) => (rule.endsWith("*") ? rule.length - 1.5 : rule.length);
  rules.sort((a, b) => reach(b) - reach(a));
  return { rules, find: (file) => rules.find(({ rule }) => fits(rule, file)) };
}

/** A picture name with "@2x" looks like an email address to the search for private details, so the list has "%40" for "@". */
const written = (name) => name.replaceAll("%", "%25").replaceAll("@", "%40");
const meant = (name) => name.replaceAll("%40", "@").replaceAll("%25", "%");

/** Reads the list of Paseo's files. A folder with a number behind it stands for all files in it. */
export function readList(text) {
  const files = [];
  const folders = [];
  let folder = "";
  for (const line of meant(text).split("\n")) {
    if (!line || line.startsWith("#")) continue;
    const whole = /^(.+\/) (\d+)$/.exec(line);
    if (whole) folders.push(whole[1]);
    else if (line.startsWith(" ")) files.push(folder + line.trimStart());
    else folder = line === "./" ? "" : line;
  }
  return { files, folders };
}

/** Writes the list of Paseo's files, with one line for each folder that is left out as a whole. */
export function writeList(files, parts) {
  const { rules, find } = finder(parts, "paseo");
  const whole = new Map();
  const single = new Map();
  for (const file of [...new Set(files)].sort()) {
    const owner = find(file);
    const folders = [...file.matchAll(/\//g)].map(({ index }) => file.slice(0, index + 1));
    const leftOut =
      owner?.part.area === LEFT_OUT &&
      folders.find((folder) => fits(owner.rule, folder) && !rules.some(({ rule }) => rule !== folder && rule.startsWith(folder)));
    if (leftOut) whole.set(leftOut, (whole.get(leftOut) ?? 0) + 1);
    else {
      const folder = folders.at(-1) ?? "./";
      single.set(folder, [...(single.get(folder) ?? []), file.slice(folders.at(-1)?.length ?? 0)]);
    }
  }
  const lines = [
    ...[...whole].map(([folder, count]) => `${folder} ${count}`),
    ...[...single].map(([folder, names]) => [folder, ...names.map((name) => ` ${name}`)].join("\n")),
  ];
  return `# The names of Paseo's files. Do not edit. README.md beside this file says how it is made.\n${written(lines.join("\n"))}\n`;
}

/** The part with the rule that has most in common with a path, for want of a better guess. */
function nearest(rules, file) {
  const common = (rule) => {
    let length = 0;
    while (length < rule.length && rule[length] === file[length]) length += 1;
    return length;
  };
  return rules.reduce((best, { part, rule }) => (common(rule) > best.length ? { part, length: common(rule) } : best), { length: 0 }).part;
}

/** The faults of files without a part, each with the line that would mend it. Files in one new folder share a fault. */
function withoutPart(files, side, { rules, find }) {
  const strays = files.filter((file) => !find(file));
  const known = [...rules.map(({ rule }) => rule), ...files.filter((file) => find(file))];
  const groups = Map.groupBy(strays, (file) => {
    const folders = [...file.matchAll(/\//g)].map(({ index }) => file.slice(0, index + 1));
    return folders.find((folder) => !known.some((name) => name.startsWith(folder))) ?? file;
  });
  return [...groups].map(([rule, members]) => {
    const part = nearest(rules, rule);
    const what = side === "ours" ? "" : "Paseo's ";
    return [
      rule.endsWith("/") ? `${what}${rule} belongs to no part (${members.length} files).` : `${what}${rule} belongs to no part.`,
      `  Add this line to ${MAP}:`,
      `    ${side} ${rule}`,
      part ? `  It goes below the part that it is about. That may be "### ${part.title}", which has what is named most like it.` : "",
      side === "ours" ? `  If Paseo has nothing like it, take a part below "## ${ONLY_OURS}".` : "",
    ].filter(Boolean).join("\n");
  });
}

/** Reads the copies: our file, Paseo's file, and the ID that Git gives to what is in Paseo's file. */
export function readCopies(text) {
  return text.split("\n").flatMap((line, index) => {
    if (index === 0 || !line) return [];
    const [ours, paseo, id, how] = line.split("\t");
    return [{ ours, paseo, id, how, line: index + 1 }];
  });
}

/** What is wrong with the map, the list and the copies, in words. `ours` are the files of this repository. */
export function faultsIn({ map, list, copies, ours }) {
  const { parts, faults } = readMap(map);
  const paseo = readList(list);
  const sides = [
    { side: "ours", files: ours },
    { side: "paseo", files: [...paseo.files, ...paseo.folders] },
  ];
  for (const { side, files } of sides) {
    const found = finder(parts, side);
    faults.push(...withoutPart(files, side, found));
    const used = new Set(files.map(found.find));
    for (const entry of found.rules.filter((rule) => !rule.coming && !used.has(rule))) {
      const files_ = files.filter((file) => fits(entry.rule, file));
      const why = files_.length
        ? "decides about no file, because longer rules fit all that it fits. Take it out"
        : side === "ours"
          ? "fits no file here. If the file or folder moved, write its new place, and otherwise take the line out"
          : `fits no file in ${LIST}. Correct it or take it out. If the files are in a folder that the list has as one line, make the list again`;
      faults.push(`${MAP}:${entry.line}: "${side} ${entry.rule}" ${why}.`);
    }
  }

  const { find } = finder(parts, "paseo");
  for (const folder of paseo.folders) {
    const area = find(folder)?.part.area;
    if (area && area !== LEFT_OUT) faults.push(`${LIST}: ${folder} is one line, but it is not left out any more. Make the list again.`);
  }

  const here = new Set(ours);
  const there = new Set(paseo.files);
  for (const { ours: copy, paseo: original, id, how, line } of readCopies(copies)) {
    const fault = (what) => faults.push(`${COPIES}:${line}: ${what}`);
    if (!here.has(copy)) fault(`${copy} is not here. If it moved, write its new place, and otherwise take the line out.`);
    if (!there.has(original)) fault(`${original} is not in ${LIST}.`);
    if (!/^[0-9a-f]{40}$/.test(id ?? "")) fault("the third column is not the ID of a file in Git.");
    if (!["whole", "part", "built"].includes(how)) fault('the last column is not "whole", "part" or "built".');
  }
  return faults;
}

/** The lines for what was still to come and is here now. This is no fault, because it would stop whoever brought it. */
export function arrived(map, ours) {
  const rules = readMap(map).parts.flatMap((part) => part.ours);
  return rules.filter(({ rule, coming }) => coming && ours.some((file) => fits(rule, file)));
}

/** What the map says about one path of Paseo, for people to read. */
export function lookUp(file, parts, copies = []) {
  const part = finder(parts, "paseo").find(file)?.part;
  if (!part) return `${file}\n  No part. It may be new in Paseo.`;
  return [
    file,
    `  ${part.area}: ${part.title}`,
    ...part.notes.map((note) => `  ${note}`),
    ...part.ours.map(({ rule, coming }) => `    ${rule}${coming ? " (coming)" : ""}`),
    ...copies.filter(({ paseo }) => paseo === file).map(({ ours, how }) => `  Copied ${how === "whole" ? "unchanged" : "in part"}: ${ours}`),
  ].join("\n");
}

const read = (file) => readFileSync(path.join(ROOT, file), "utf8");

/** The files that Git keeps here or would add, without those that were just deleted. */
function ourFiles() {
  const run = spawnSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "-z"], { cwd: ROOT, encoding: "utf8", maxBuffer: 2 ** 28 });
  if (run.status !== 0) throw new Error(run.stderr || "git ls-files failed");
  const gone = spawnSync("git", ["ls-files", "--deleted", "-z"], { cwd: ROOT, encoding: "utf8", maxBuffer: 2 ** 28 });
  const deleted = new Set(gone.stdout.split("\0"));
  return [...new Set(run.stdout.split("\0"))].filter((file) => file && !deleted.has(file));
}

const pathsFromInput = () => readFileSync(0, "utf8").split("\n").map((line) => line.trim()).filter(Boolean);

function main([command, ...paths]) {
  if (command === "look-up") {
    const { parts } = readMap(read(MAP));
    const copies = readCopies(read(COPIES));
    for (const file of paths.length ? paths : pathsFromInput()) console.log(lookUp(file, parts, copies));
  } else if (command === "list" && !paths.length) {
    process.stdout.write(writeList(pathsFromInput(), readMap(read(MAP)).parts));
  } else if (command === undefined) {
    const missing = [MAP, LIST, COPIES].filter((file) => !existsSync(path.join(ROOT, file)));
    if (missing.length) throw new Error(`Missing: ${missing.join(", ")}`);
    const ours = ourFiles();
    const faults = faultsIn({ map: read(MAP), list: read(LIST), copies: read(COPIES), ours });
    for (const fault of faults) console.error(fault);
    const here = arrived(read(MAP), ours);
    if (here.length) {
      console.log(`These are here now. When you next change ${MAP}, write "ours" for "coming" in their lines. Nothing fails until then:`);
      for (const { rule, line } of here) console.log(`  line ${line}: ${rule}`);
    }
    console.log(`Looked for the parts of ${ours.length} files here, and of Paseo's. Found ${faults.length} faults.`);
    if (faults.length) process.exitCode = 1;
  } else {
    throw new Error("Usage: node scripts/upstream-map.mjs [look-up [paths] | list]");
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 2;
  }
}
