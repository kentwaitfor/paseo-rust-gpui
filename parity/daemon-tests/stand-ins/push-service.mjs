// Stands in for Expo's push service in a daemon that runs in Node. NODE_OPTIONS loads this file before the daemon.
// It writes each request to the file in PARITY_PUSH_LOG as one line of JSON, and nothing is sent.
import { appendFileSync } from "node:fs";

const PUSH_URL = "https://exp.host/--/api/v2/push/send";
const send = globalThis.fetch;

globalThis.fetch = async (url, options) => {
  if (String(url) !== PUSH_URL) return send(url, options);
  const messages = JSON.parse(options.body);
  appendFileSync(process.env.PARITY_PUSH_LOG, `${JSON.stringify(messages)}\n`);
  return Response.json({ data: messages.map((_, index) => ({ status: "ok", id: `ticket-${index}` })) });
};
