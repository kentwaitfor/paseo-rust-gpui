export async function run({ page, shot }) {
  await page.getByRole("button", { name: "Modal examples", exact: true }).click();
  await page.getByText("Modal body examples").waitFor();
  await shot("main");
  for (const mode of ["Form", "Custom inset", "Full bleed", "ScrollView", "FlatList", "Horizontal"]) {
    await page.getByRole("button", { name: `Open ${mode}`, exact: true }).click();
    await page.mouse.move(5, 790);
    await shot(mode.toLowerCase().replace(" ", "-"));
    if (mode === "Form") {
      await page.getByRole("textbox", { name: "Paste here" }).fill("Some text");
      await page.getByRole("button", { name: "Copy text", exact: true }).click();
      await page.mouse.move(5, 790);
      await page.waitForTimeout(300);
      await shot("form-copied");
    }
    await page.getByRole("button", { name: "Close", exact: true }).last().click();
    await page.getByText(/^Modal example:/).waitFor({ state: "detached" });
  }
}
