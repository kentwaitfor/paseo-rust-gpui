import type { DaemonProgram } from "./daemon.ts";
import type { Frame, Json } from "./frames.ts";
import type { Scenario } from "./scenarios/index.ts";
import { World } from "./world.ts";

export interface Recording {
  /** Temporary paths of this run, and the name each gets when recordings are compared. */
  places: Record<string, string>;
  frames: Frame[];
  state: Json;
}

export async function record(
  program: DaemonProgram,
  scenario: Scenario,
  label: string,
): Promise<Recording> {
  const world = await World.create(program, `${label}/${scenario.name}`, scenario.env);
  try {
    await scenario.run(world);
    await world.settle();
    const state = await world.finalState();
    return {
      places: {
        [world.root]: "<root>",
        // Paseo names a folder after the project path, with dashes for slashes.
        [world.root.slice(1).replaceAll("/", "-")]: "<root-name>",
      },
      frames: [...world.recorder.frames],
      state,
    };
  } finally {
    await world.dispose();
  }
}
