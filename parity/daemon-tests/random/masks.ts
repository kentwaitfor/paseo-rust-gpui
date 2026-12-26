// Hides what is new in each run, so that the two daemons can be compared. An id gets a number where it is first seen, so
// it still has to be the same one everywhere.

/** Times of the file system and names that both daemons make up for each request or start. */
const LEFT_OUT = new Set(["requestId", "generation", "modifiedAt", "revision"]);
/** How many rows a conversation has. Both daemons put together what comes within 60 milliseconds. */
for (const name of ["seq", "seqStart", "seqEnd", "sourceSeqRanges", "minSeq", "maxSeq", "nextSeq", "collapsed"]) LEFT_OUT.add(name);
/** Paseo's Codex turns have a counter in their id. The port's have none, and nobody reads it. */
const ID = /(?:codex-turn-)?(?<![0-9a-f])[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}(?:-\d+)?|\b(?:wks|prj|srv)_[0-9a-f]+\b/g;
const TIME = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z/g;
/** The part of a worktree's folder that is made from the folder of its repository. */
const FOLDER = /(?<=\/worktrees\/)[0-9a-z]{8}(?=[/"\\])/g;
const COMMIT = /\b[0-9a-f]{40}\b/g;
/** Later than 2020, in milliseconds. */
const CLOCK = 1_577_836_800_000;

export class Masks {
  readonly #root: string;
  readonly #ids = new Map<string, string>();

  constructor(root: string) {
    this.#root = root;
  }

  hide(value: unknown): unknown {
    const text = JSON.stringify(value, (key, inner) => {
      if (LEFT_OUT.has(key)) return undefined;
      return typeof inner === "number" && inner > CLOCK ? "<time>" : inner;
    });
    const hidden = text
      .replaceAll(this.#root, "<root>")
      .replace(TIME, "<time>")
      .replace(FOLDER, "<folder>")
      .replace(COMMIT, "<commit>")
      .replace(ID, (id) => {
        const name = this.#ids.get(id) ?? `<id ${this.#ids.size + 1}>`;
        this.#ids.set(id, name);
        return name;
      });
    return JSON.parse(hidden) as unknown;
  }
}

/** Each value that is not the same, by its place. */
export function differences(original: unknown, port: unknown, at = ""): string[] {
  if (original && port && typeof original === "object" && typeof port === "object") {
    const [one, other] = [original, port] as [Record<string, unknown>, Record<string, unknown>];
    const names = [...new Set([...Object.keys(one), ...Object.keys(other)])];
    return names.flatMap((name) => differences(one[name], other[name], `${at}/${name}`));
  }
  return original === port ? [] : [`${at}: ${JSON.stringify(original)} in Paseo, ${JSON.stringify(port)} in the port`];
}
