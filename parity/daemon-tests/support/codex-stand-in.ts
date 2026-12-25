import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";

export interface CodexRequest {
  /** The program that got it. A daemon starts one for each open agent, and others for short questions. */
  pid: number;
  /** The workspace that the daemon told the program about. */
  workspaceId?: string;
  /** What the program was started with, as far as the names begin with TEST_. */
  variables: Record<string, string>;
  method: string;
  params: Record<string, unknown>;
}

const WAIT_MS = 10_000;

/** Steers the stand-in for `codex` of one user from the outside, and tells what the daemons asked it. */
export class CodexStandIn {
  readonly #folder: string;

  constructor(userHome: string) {
    this.#folder = path.join(userHome, ".codex");
    mkdirSync(path.join(this.#folder, "stand-in-hold"), { recursive: true });
    mkdirSync(path.join(this.#folder, "stand-in-fail"), { recursive: true });
  }

  /** Programs that start from now on say that they have this version, and leave out what it does not have. */
  pretendToBe(version: string): void {
    writeFileSync(path.join(this.#folder, "stand-in-version"), version);
  }

  /** From now on, requests with this method get no answer until `release`. With "exit" the program does not end. */
  hold(method: string): void {
    writeFileSync(this.#file("stand-in-hold", method), "");
  }

  release(method: string): void {
    rmSync(this.#file("stand-in-hold", method), { force: true });
  }

  /** The next request with this method fails, if its parameters contain the text. */
  failOnce(method: string, message: string, containing = ""): void {
    writeFileSync(this.#file("stand-in-fail", method), JSON.stringify({ message, containing }));
  }

  /** All requests with this method fail. */
  failAlways(method: string, message: string): void {
    writeFileSync(this.#file("stand-in-fail", method), JSON.stringify({ message, containing: "", always: true }));
  }

  /** Requests with this method are answered again. */
  stopFailing(method: string): void {
    rmSync(this.#file("stand-in-fail", method), { force: true });
  }

  /** The program has these skills from now on. */
  offerSkills(skills: Record<string, unknown>[]): void {
    writeFileSync(path.join(this.#folder, "stand-in-skills.json"), JSON.stringify(skills));
  }

  /** The program can make plans from now on. "PLAN a | b" and "PROPOSE text" let it do so. */
  offerPlans(): void {
    const modes = [
      { name: "Plan", mode: "plan" },
      { name: "Code", mode: "default" },
    ];
    writeFileSync(path.join(this.#folder, "stand-in-modes.json"), JSON.stringify(modes));
  }

  /** From now on, a message can join a turn that runs. */
  takeSteers(): void {
    writeFileSync(path.join(this.#folder, "stand-in-steers"), "");
  }

  /**
   * How it tells that a conversation gets shorter, after "/compact" or in a turn with the prompt "COMPACT". The steps
   * "start a" and "end a" are about the item "a", "news" is the older message, and what follows "over" comes after the
   * turn.
   */
  compactWith(...steps: string[]): void {
    writeFileSync(path.join(this.#folder, "stand-in-compacts"), steps.join(", "));
  }

  /** Adds text to the message of a turn that was started with the prompt SAY_WHAT_THE_TEST_SAYS. */
  say(text: string): void {
    this.#append("stand-in-say", text);
  }

  /** One step of a turn that nobody asked for. It belongs to the only agent of the daemon. */
  ownTurn(kind: "start" | "end"): void;
  ownTurn(kind: "say", text: string): void;
  ownTurn(kind: string, text?: string): void {
    this.#append("stand-in-own-turns", JSON.stringify({ kind, text }));
  }

  requests(...methods: string[]): CodexRequest[] {
    const log = path.join(this.#folder, "stand-in.jsonl");
    if (!existsSync(log)) return [];
    return readFileSync(log, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line) as CodexRequest)
      .filter(({ method }) => methods.includes(method));
  }

  /** Waits until this many requests with this method have come. */
  async arrived(method: string, count = 1): Promise<void> {
    const deadline = Date.now() + WAIT_MS;
    while (this.requests(method).length < count) {
      if (Date.now() > deadline) throw new Error(`Codex was not asked ${method} within ${WAIT_MS} ms`);
      await delay(20);
    }
  }

  /** The prompts of all turns. */
  prompts(): string[] {
    return this.requests("turn/start").map(({ params }) =>
      (params.input as { text?: string }[]).map(({ text }) => text ?? "").join(""),
    );
  }

  /** How many programs that had an agent's conversation open have ended. */
  closedSessions(): number {
    const pids = new Set(this.requests("thread/start", "thread/resume").map(({ pid }) => pid));
    return [...pids].filter((pid) => !isRunning(pid)).length;
  }

  #append(name: string, content: string): void {
    const folder = path.join(this.#folder, name);
    mkdirSync(folder, { recursive: true });
    const next = path.join(folder, String(readdirSync(folder).length));
    // The stand-in must not read half a file.
    writeFileSync(`${folder}.tmp`, content);
    renameSync(`${folder}.tmp`, next);
  }

  #file(folder: string, method: string): string {
    return path.join(this.#folder, folder, method.replaceAll("/", "_"));
  }
}

export function isRunning(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}
