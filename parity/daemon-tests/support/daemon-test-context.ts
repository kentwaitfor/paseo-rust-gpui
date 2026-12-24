// From Paseo 0.22.4, packages/server/src/server/test-utils/daemon-test-context.ts. The daemon is a program here.
import { DaemonClient } from "./daemon-client.ts";
import { TestDaemon, type TestDaemonOptions } from "./daemon-program.ts";

export interface DaemonTestContext {
  daemon: TestDaemon;
  client: DaemonClient;
  cleanup: () => Promise<void>;
}

export async function createDaemonTestContext(
  options?: TestDaemonOptions,
): Promise<DaemonTestContext> {
  const daemon = await TestDaemon.start(options);
  const client = new DaemonClient({ url: daemon.url });
  try {
    await client.connect();
    await client.fetchAgents({ subscribe: {} });
  } catch (error) {
    await client.close();
    await daemon.close();
    throw error;
  }
  return {
    daemon,
    client,
    cleanup: async () => {
      await client.close();
      await daemon.close();
    },
  };
}
