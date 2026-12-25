// Paseo's own relay on this machine, and a daemon that uses it. No test may use the hosted relay.
import { ConnectionOfferSchema, type ConnectionOffer } from "@getpaseo/protocol/connection-offer";
import { DaemonClient } from "./daemon-client.ts";
import { TestDaemon, type TestDaemonOptions } from "./daemon-program.ts";
import { LocalRelay } from "./local-relay.ts";

/** The settings that send a daemon to the relay on `port`. */
export function useRelay(port: number): Record<string, string> {
  return {
    PASEO_RELAY_ENABLED: "1",
    PASEO_RELAY_ENDPOINT: `127.0.0.1:${port}`,
    PASEO_RELAY_USE_TLS: "false",
    PASEO_RELAY_PUBLIC_USE_TLS: "false",
  };
}

export interface RelayContext {
  relay: LocalRelay;
  daemon: TestDaemon;
  offer: ConnectionOffer;
  cleanup: () => Promise<void>;
}

/** `through` is a port in front of the relay for the daemon, so that a test can watch the line. */
export async function createRelayContext(
  options: TestDaemonOptions = {},
  through?: (relayPort: number) => Promise<number>,
): Promise<RelayContext> {
  const relay = await LocalRelay.start();
  let daemon: TestDaemon | undefined;
  try {
    const port = (await through?.(relay.port)) ?? relay.port;
    daemon = await TestDaemon.start({ ...options, env: { ...useRelay(port), ...options.env } });
    const offer = decodeOffer(await pairingUrl(daemon, options.env?.PASEO_PASSWORD));
    const started = daemon;
    return {
      relay,
      daemon,
      offer,
      cleanup: async () => {
        await started.close();
        await relay.stop();
      },
    };
  } catch (error) {
    await daemon?.close();
    await relay.stop();
    throw error;
  }
}

/** Paseo's tests make the link themselves. Here the daemon is asked for it. */
export async function pairingUrl(daemon: TestDaemon, password?: string): Promise<string> {
  const client = new DaemonClient({ url: daemon.url, password });
  try {
    await client.connect();
    const { url } = await client.getDaemonPairingOffer();
    if (!url) throw new Error("Expected relay pairing URL to be available");
    return url;
  } finally {
    await client.close();
  }
}

export function decodeOffer(url: string): ConnectionOffer {
  const marker = "#offer=";
  const at = url.indexOf(marker);
  if (at === -1) throw new Error(`missing ${marker} fragment: ${url}`);
  const json = Buffer.from(url.slice(at + marker.length), "base64url").toString("utf8");
  return ConnectionOfferSchema.parse(JSON.parse(json));
}
