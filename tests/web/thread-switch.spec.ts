import { expect, test, type Page } from "@playwright/test";

async function start(page: Page, prompt: string) {
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByTestId("picker-search").locator("input").fill("tools");
  await page.getByTestId("model-tools").click();
  await page.locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("conversation")).toContainText(prompt);
  await expect(page.getByTestId("conversation").getByTestId("worked").last()).toBeVisible({ timeout: 20000 });
}

test("search opens a thread that has not been loaded since the reload", async ({ page }) => {
  await page.goto("/");
  await start(page, "Blank probe long");
  for (let turn = 2; turn <= 8; turn += 1) {
    await page.locator("textarea").fill(`Long turn ${turn}`);
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("conversation").getByTestId("worked")).toHaveCount(turn, { timeout: 20000 });
  }
  await start(page, "Blank probe short");
  await page.reload();
  await page.getByTestId("sidebar").getByText("Blank probe long").first().click();
  await expect(page.getByTestId("conversation")).toContainText("Blank probe long");
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByTestId("search-command").locator("input").fill("Blank probe short");
  await page.getByTestId("search-dialog").getByText("Blank probe short").first().click();
  await expect(page.getByTestId("thread-title")).toContainText("Blank probe short");
  await expect(page.getByTestId("conversation")).toContainText("Blank probe short", { timeout: 5000 });
});
