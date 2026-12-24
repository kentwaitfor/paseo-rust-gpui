#!/usr/bin/env node
// A stand-in for Claude Code. With "spawn subagents" it starts two helpers, and only one of them
// comes to an end. With "wake up" that one starts again.
if (process.argv.includes("--version")) {
  console.log("2.1.300 (Claude Code)");
  process.exit(0);
}
const session = "11111111-1111-4111-8111-111111111111";
const out = (message) => {
  const own = { session_id: session, uuid: require("node:crypto").randomUUID() };
  process.stdout.write(`${JSON.stringify({ ...own, ...message })}\n`);
};
const system = (subtype, more) => out({ type: "system", subtype, ...more });
const starts = (task, id, name) => {
  const input = { name, subagent_type: "Explore", description: name, prompt: "Look" };
  says([{ type: "tool_use", id, name: "Agent", input }], null);
  const about = { subagent_type: "Explore", description: name, prompt: "", is_backgrounded: true };
  system("task_started", { task_id: task, tool_use_id: id, task_type: "local_agent", ...about });
};
const usage = { input_tokens: 1, output_tokens: 1 };
const says = (content, parent) => {
  const message = { id: `m-${Math.random()}`, type: "message", role: "assistant", content, usage };
  out({ type: "assistant", parent_tool_use_id: parent, message: { ...message, model: "claude" } });
};

const answers = {
  "spawn subagents"() {
    starts("task-1", "child-finished", "Researcher");
    says([{ type: "text", text: "Subagent findings" }], "child-finished");
    const end = { status: "completed", summary: "done", output_file: "" };
    system("task_notification", { task_id: "task-1", tool_use_id: "child-finished", ...end });
    starts("task-2", "child-running", "Worker");
  },
  "wake up"() {
    starts("task-1", "child-finished", "Researcher");
  },
};

require("node:readline")
  .createInterface({ input: process.stdin })
  .on("line", (line) => {
    const message = JSON.parse(line);
    if (message.type === "control_request") {
      const response = { commands: [], models: [], account: {} };
      const answer = { subtype: "success", request_id: message.request_id, response };
      out({ type: "control_response", response: answer });
    } else if (message.type === "user") {
      const { content } = message.message;
      const text = typeof content === "string" ? content : content[0].text;
      const about = { cwd: process.cwd(), tools: [], mcp_servers: [], model: "claude" };
      system("init", { ...about, permissionMode: "default" });
      answers[text]?.();
      const result = { duration_ms: 1, duration_api_ms: 1, num_turns: 1, result: "ok", usage };
      const end = { is_error: false, total_cost_usd: 0, modelUsage: {}, permission_denials: [] };
      out({ type: "result", subtype: "success", ...result, ...end });
      system("session_state_changed", { state: "idle" });
    }
  })
  .on("close", () => process.exit(0));
