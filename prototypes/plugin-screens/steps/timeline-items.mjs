// The mock provider makes no tasks, so its shell call is changed into the tool call of Pi that this plugin draws.

const progress = {
  running: ["completed", "in_progress", "pending"],
  completed: ["completed", "completed", "completed"],
};
const names = ["Read the code", "Change the parser, and explain in the description why the old way of reading it lost lines", "Run the tests"];

export function change(message) {
  let changed = false;
  JSON.stringify(message, (_, value) => {
    if (value?.type === "tool_call" && value.name === "bash") {
      const tasks = names.map((subject, id) => ({ id, subject, status: (progress[value.status] ?? progress.running)[id] }));
      Object.assign(value, { name: "todo", detail: { type: "unknown", input: {}, output: { details: { tasks } } } });
      changed = true;
    }
    return value;
  });
  return changed ? message : undefined;
}

export async function run({ page, shot, client, agentId }) {
  await client.sendAgentMessage(agentId, "Hold a running shell tool call for 4000ms");
  await page.getByText("Pi tasks").waitFor();
  await page.mouse.move(5, 790);
  await shot("running");
  // What is finished is folded up.
  await page.getByText("Used 1 other tool").click({ timeout: 15_000 });
  await page.getByText("3/3").waitFor({ timeout: 10_000 });
  await page.mouse.move(5, 790);
  await shot("done");
}
