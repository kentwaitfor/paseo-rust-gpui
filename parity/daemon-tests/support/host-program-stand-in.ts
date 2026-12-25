import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import path from "node:path";

export interface HostAnswer {
  /** The first words of the command, after the name of the program. The last answer that fits counts. */
  to: string;
  json?: unknown;
  text?: string;
  /** The command fails and says this. */
  fails?: string;
  /** This only counts once there was a command with these first words. */
  after?: string;
  /** What the command does to repositories of the test, as lines for a shell in the folder of the command. */
  runs?: string;
}

/** Tells the stand-in for the program of a code host, such as `gh`, what to answer, and what the daemon asked it. */
export class HostProgramStandIn {
  readonly #folder: string;
  #answers: HostAnswer[] = [];

  constructor(folder: string) {
    this.#folder = folder;
    mkdirSync(folder, { recursive: true });
  }

  /** Adds answers. A later one counts more than an earlier one. */
  answer(...answers: HostAnswer[]): void {
    this.#answers = [...this.#answers, ...answers];
    const file = path.join(this.#folder, "answers.json");
    writeFileSync(`${file}.new`, JSON.stringify(this.#answers));
    renameSync(`${file}.new`, file);
  }

  /** Every command so far, with what `GH_HOST` was. Only `gh` gets that, for hosts other than github.com. */
  calls(): { args: string[]; host: string | null }[] {
    const file = path.join(this.#folder, "calls.jsonl");
    if (!existsSync(file)) return [];
    const lines = readFileSync(file, "utf8").split("\n").slice(0, -1);
    return lines.map((line) => JSON.parse(line));
  }
}
