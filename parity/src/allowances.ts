import { compare, type Difference } from "./compare.ts";
import type { Json } from "./frames.ts";
import type { Normalized } from "./normalize.ts";

/**
 * Differences that a check lets pass because the original has them too, depending on the machine it
 * runs on. Unlike the masks in `rules.ts`, these leave the recordings as they are. Only the maintainer
 * adds to this list. Both were approved on 24 December 2026.
 */
const MACHINE_KIND = /^channels\.connection \d+\[\d+\]\.text\.message\.payload\.machineKind$/;
/** Every kind that Paseo 0.22.4 can report. */
const MACHINE_KINDS: unknown[] = [
  "laptop",
  "desktop",
  "mini",
  "workstation",
  "cloud",
  "container",
  "board",
  "server",
];

const LISTED_GIT_DETAILS =
  /^channels\.reply <id \d+>\[\d+\]\.text\.message\.payload\.entries\[\d+\]\.(gitRuntime|githubRuntime)$/;

/**
 * The differences that count. `other` is the saved result of the same scenario on the other system.
 */
export function unexplained(wanted: Normalized, got: Normalized, other: Normalized): Difference[] {
  let unlikeOther: string[] | undefined;
  return compare(wanted, got).filter((difference) => {
    const { where } = difference;
    // Describes the computer. Paseo leaves it out when it cannot tell.
    if (MACHINE_KIND.test(where)) return !isKind(difference.wanted) || !isKind(difference.got);
    // Paseo reads these just after a project opens, so a list requested at once may or may not have
    // them. Where the recording was too early, they have to be the ones the other system recorded.
    if (LISTED_GIT_DETAILS.test(where) && difference.wanted === undefined) {
      unlikeOther ??= compare(other, got).map((unlike) => unlike.where);
      return unlikeOther.some((place) => place === where || place.startsWith(`${where}.`));
    }
    return true;
  });
}

const isKind = (value: Json | undefined) => value === undefined || MACHINE_KINDS.includes(value);
