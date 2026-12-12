import { expect, type Page } from "@playwright/test";

export async function pickScenario(page: Page, model: string, trigger: "new-agent-menu" | "agent-menu" = "new-agent-menu") {
  await page.getByTestId(`model-${model}`).click();
  await expect(page.getByTestId(trigger)).toContainText(model);
  const search = page.getByTestId("picker-search");
  await expect(search.locator("input")).toHaveValue(model);
  await page.keyboard.press("Escape");
  await expect(search).toBeHidden();
}
