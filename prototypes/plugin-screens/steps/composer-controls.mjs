export async function run({ page, shot }) {
  await page.getByRole("button", { name: "Insert checklist", exact: true }).waitFor();
  await page.mouse.move(5, 790);
  await shot("composer");
  await page.getByRole("button", { name: "Context length", exact: true }).hover();
  await page.waitForTimeout(400);
  await shot("tooltip");
  await page.getByRole("button", { name: "Context length", exact: true }).click();
  await page.waitForTimeout(400);
  await shot("select");
  await page.getByText("Long", { exact: true }).click();
  await page.getByRole("button", { name: "Needs review", exact: true }).click();
  await page.getByRole("button", { name: "Insert checklist", exact: true }).click();
  await page.mouse.move(5, 790);
  await page.waitForTimeout(400);
  await shot("changed");
}
