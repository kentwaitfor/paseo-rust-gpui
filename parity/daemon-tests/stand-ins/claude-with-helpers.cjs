#!/usr/bin/env node
// A stand-in for Claude Code. With "spawn subagents" it starts two helpers, and only one of them
// comes to an end. With "wake up" that one starts again. The helper of "Start background work" ends
// after the reply. The command of "wait in the background" cannot be stopped: the program ends instead, with the code
// or the signal in ENDS_WITH, or it refuses.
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
/** Older versions of Claude Code call the tool "Task", and it takes no name. */
const starts = (task, id, name, tool = "Agent") => {
  const input = { ...(tool === "Agent" && { name }), subagent_type: "Explore", description: name, prompt: "Look" };
  says([{ type: "tool_use", id, name: tool, input }], null);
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
  async "Start background work"() {
    starts("task-3", "child-late", "Audit the migrations", "Task");
    says([{ type: "text", text: "Audit started." }], null);
    // The daemon gathers text for a moment before it keeps it.
    await new Promise((resolve) => setTimeout(resolve, 500));
    const found = { type: "tool_result", tool_use_id: "child-late", content: "Found 2 unsafe migrations." };
    out({ type: "user", parent_tool_use_id: null, message: { role: "user", content: [found] } });
  },
  "Any findings?"() {
    says([{ type: "text", text: "Two migrations are unsafe." }], null);
  },
  "wait in the background"() {
    const [task, id, description] = ["task-4", "shell", "Wait"];
    const input = { command: "sleep 100", description, run_in_background: true };
    says([{ type: "tool_use", id, name: "Bash", input }], null);
    system("task_started", { task_id: task, tool_use_id: id, task_type: "local_bash", description });
    system("background_tasks_changed", { tasks: [{ task_id: task, task_type: "local_bash", description }] });
  },
  "wake up"() {
    starts("task-1", "child-finished", "Researcher");
  },
};

function stopTask(request) {
  const how = process.env.ENDS_WITH;
  if (how.startsWith("SIG")) return process.kill(process.pid, how);
  if (how !== "") process.exit(Number(how));
  out({ type: "control_response", response: { subtype: "error", request_id: request, error: "No such task" } });
}

require("node:readline")
  .createInterface({ input: process.stdin })
  .on("line", async (line) => {
    const message = JSON.parse(line);
    if (message.type === "control_request" && message.request.subtype === "stop_task") {
      stopTask(message.request_id);
    } else if (message.type === "control_request") {
      const response = { commands: [], models: [], account: {} };
      const answer = { subtype: "success", request_id: message.request_id, response };
      out({ type: "control_response", response: answer });
    } else if (message.type === "user") {
      const { content } = message.message;
      const text = typeof content === "string" ? content : content[0].text;
      const about = { cwd: process.cwd(), tools: [], mcp_servers: [], model: "claude" };
      system("init", { ...about, permissionMode: "default" });
      await answers[text]?.();
      const result = { duration_ms: 1, duration_api_ms: 1, num_turns: 1, result: "ok", usage };
      const end = { is_error: false, total_cost_usd: 0, modelUsage: {}, permission_denials: [] };
      out({ type: "result", subtype: "success", ...result, ...end });
      system("session_state_changed", { state: "idle" });
    }
  })
  .on("close", () => process.exit(0));
