#!/usr/bin/env node
// Stands before the stand-in for Codex, and has a database that only one server can open at a time, as Codex once had.
// The first servers fail as often as BROKEN_STARTS says. Each start and each failure gets a line in STARTS.
import { spawn } from "node:child_process";
import { appendFileSync, mkdirSync, readFileSync, rmdirSync } from "node:fs";
import path from "node:path";

const { STARTS, BROKEN_STARTS } = process.env;
const program = path.join(import.meta.dirname, "codex.ts");
const isServer = process.argv.includes("app-server");
const database = `${STARTS}.open`;

function fail() {
  appendFileSync(STARTS, "failed\n");
  console.error("Error: failed to initialize sqlite state runtime under /home/user/.codex");
  process.exit(1);
}

if (isServer) {
  appendFileSync(STARTS, "start\n");
  if (readFileSync(STARTS, "utf8").split("failed").length <= Number(BROKEN_STARTS)) fail();
  try {
    mkdirSync(database);
  } catch {
    fail();
  }
}
const server = spawn(process.execPath, [program, ...process.argv.slice(2)], { stdio: ["pipe", "pipe", "inherit"] });
process.stdin.pipe(server.stdin);
if (isServer) {
  await new Promise((resolve) => setTimeout(resolve, 100));
  rmdirSync(database);
}
server.stdout.pipe(process.stdout);
server.once("exit", (code) => process.exit(code ?? 1));
