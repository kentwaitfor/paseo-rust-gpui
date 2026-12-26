// What the stand-ins' model does with a prompt: a command to run, and a reply. After Paseo 0.22.4's fake provider,
// packages/server/src/server/test-utils/fake-agent-client.ts. That one only claims to run its commands. The
// stand-ins run them, so a stopped command really has to stop.

/** The shell command that the prompt asks for. */
export function commandIn(prompt: string): string | null {
  const quoted = /(?:(?:run the|with the exact) command|shell tool to run:) `([^`]+)`/i.exec(prompt);
  if (quoted) return quoted[1] ?? null;
  const plain = /^run(?: this bash command)?:\s*(.+)$/i.exec(prompt.trim());
  return plain?.[1] ?? null;
}

/** `earlier` are the prompts before this one in the same conversation. */
export function replyTo(prompt: string, earlier: string[]): string {
  const lower = prompt.toLowerCase();
  const exactly =
    /respond with exactly:\s*([^\n\r]+)\s*$/i.exec(prompt) ??
    /respond with exactly:\s*([^\n\r]+)/i.exec(prompt);
  if (exactly) return (exactly[1] ?? "").trim();
  const json = /return exactly (\{.*\}) and nothing else/i.exec(prompt);
  if (json) return json[1] ?? "";
  if (lower.includes("return valid json with a short summary")) return '{"summary":"All is well."}';
  if (lower.includes("what did i ask you to say earlier")) {
    const said = earlier.map((before) => /say '([^']+)'/i.exec(before)?.[1]).find(Boolean);
    return `You asked me to say ${said ?? "nothing"}.`;
  }
  if (lower.includes("what was the project name")) {
    const told = earlier.map((before) => /remember this project name[^"]*"([^"]+)"/i.exec(before)?.[1]);
    return told.find(Boolean) ?? "unknown";
  }
  if (lower.includes("what was the marker")) {
    const told = earlier.map((before) => /remember this marker[^"]*"([^"]+)"/i.exec(before)?.[1]);
    return told.find(Boolean) ?? "unknown";
  }
  if (lower.includes("state saved")) return "state saved";
  if (lower.includes("timeline test")) return "timeline test";
  if (lower.includes("quick brown fox") && lower.includes("lazy dog")) {
    return "The quick brown fox jumps over the lazy dog. Then the fox ran away.";
  }
  if (lower.includes("stop")) return "Stopped.";
  return "Hello world";
}
