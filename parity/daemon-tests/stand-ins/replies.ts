// The replies of Paseo 0.22.4's fake provider, packages/server/src/server/test-utils/fake-agent-client.ts.

export function replyTo(prompt: string): string {
  const lower = prompt.toLowerCase();
  const exactly =
    /respond with exactly:\s*([^\n\r]+)\s*$/i.exec(prompt) ??
    /respond with exactly:\s*([^\n\r]+)/i.exec(prompt);
  if (exactly) return (exactly[1] ?? "").trim();
  if (lower.includes("state saved")) return "state saved";
  if (lower.includes("timeline test")) return "timeline test";
  if (lower.includes("stop")) return "Stopped.";
  return "Hello world";
}
