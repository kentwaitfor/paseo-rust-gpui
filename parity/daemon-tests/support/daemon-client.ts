// From Paseo 0.22.4, packages/server/src/server/test-utils/daemon-client.ts.
import {
  type DaemonClientConfig as SharedDaemonClientConfig,
  DaemonClient as SharedDaemonClient,
  type WebSocketLike,
} from "@getpaseo/client/internal/daemon-client";
import { connect } from "node:net";
import { WebSocket } from "ws";

export type DaemonClientConfig = Omit<
  SharedDaemonClientConfig,
  "webSocketFactory" | "transportFactory" | "clientId"
> & { clientId?: string; socketPath?: string };

let testClientCounter = 0;

function nextTestClientId(): string {
  testClientCounter += 1;
  return `clid_test_client_${testClientCounter}`;
}

export class DaemonClient extends SharedDaemonClient {
  constructor(config: DaemonClientConfig) {
    super({
      ...config,
      clientId: config.clientId ?? nextTestClientId(),
      webSocketFactory: (url, options) =>
        new WebSocket(url, options?.protocols, {
          headers: options?.headers,
          ...(config.socketPath && { createConnection: () => connect(config.socketPath!) }),
        }) as unknown as WebSocketLike,
    });
  }
}
