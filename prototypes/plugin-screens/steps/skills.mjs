// The mock provider has no skills, so what the plugin's server answers is changed into made-up ones.

import { readFileSync } from "node:fs";

const answers = JSON.parse(readFileSync(new URL("skills-answers.json", import.meta.url), "utf8"));

export function change(message) {
  const inner = message.message ?? message;
  if (process.env.SHOW && /rpc/.test(inner.type)) console.log(JSON.stringify(inner).slice(0, 300));
  const isList = inner.type === "plugin.rpc.invoke.response";
  // The server finds no file to read.
  const isRead = inner.type === "rpc_error" && inner.payload.requestType === "plugin.rpc.invoke.request";
  if (!isList && !isRead) return;
  const { requestId } = inner.payload;
  inner.type = "plugin.rpc.invoke.response";
  inner.payload = { requestId, output: answers[isList ? "skills.list" : "skills.read"] };
  return message;
}

export async function run({ page, shot }) {
  const pill = page.getByRole("button", { name: "Skills", exact: true }).first();
  await page.getByText("Skills 9").waitFor({ timeout: 15_000 });
  await page.mouse.move(5, 790);
  await shot("pill");
  await pill.click();
  await page.getByText("release-notes").waitFor({ timeout: 10_000 });
  await page.mouse.move(5, 790);
  await shot("popover");
  await page.getByText("review", { exact: true }).click();
  await page.getByText("Invoke", { exact: true }).waitFor({ timeout: 10_000 });
  await page.mouse.move(5, 790);
  await shot("popover-detail");
  await page.getByText("← All skills").click();
  await page.getByRole("button", { name: "Open the Skills tab" }).click();
  await page.getByText("release-notes").waitFor({ timeout: 10_000 });
  await page.mouse.move(5, 790);
  await shot("panel");
  await page.getByPlaceholder("Search skills").fill("re");
  await shot("search");
  await page.getByPlaceholder("Search skills").fill("");
  await page.getByText("review", { exact: true }).click();
  await page.getByText("Invoke", { exact: true }).waitFor({ timeout: 10_000 });
  await page.getByPlaceholder("Arguments (optional)").fill("the last change");
  await page.mouse.move(5, 790);
  await shot("detail");
}
