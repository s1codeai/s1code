import { expect, test, type Page } from "@playwright/test";
import { pickScenario } from "./scenarios";

const worked = (page: Page) => page.getByTestId("conversation").getByTestId("worked").filter({ visible: true });

async function start(page: Page, prompt: string) {
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByTestId("picker-search").locator("input").fill("tools");
  await pickScenario(page, "tools");
  await page.locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("conversation")).toContainText(prompt);
  await expect(worked(page).last()).toBeVisible({ timeout: 20000 });
}

test("search opens a thread that has not been loaded since the reload, and keeps it live", async ({ page }) => {
  await page.goto("/");
  const prompt = "Check why a short conversation opens with a blank transcript after reloading";
  await start(page, prompt);
  await expect(page.getByTestId("thread-title")).toHaveText("Generated Title");
  await start(page, "Blank probe long");
  for (let turn = 2; turn <= 8; turn += 1) {
    await page.locator("textarea").fill(`Long turn ${turn}`);
    await page.keyboard.press("Enter");
    await expect(worked(page)).toHaveCount(turn, { timeout: 20000 });
  }
  await page.reload();
  await expect(page.getByTestId("thread-title")).toContainText("Blank probe long");
  await expect(page.getByTestId("conversation")).toContainText("Long turn 8");
  await page.keyboard.press("ControlOrMeta+k");
  await page.getByTestId("search-command").locator("input").fill("Generated Title");
  await page.getByTestId("search-dialog").getByText("Generated Title").first().click();
  await expect(page.getByTestId("thread-title")).toContainText("Generated Title");
  await expect(page.getByTestId("conversation")).toContainText(prompt, { timeout: 5000 });
  await page.locator("textarea").fill("Short follow up");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("conversation")).toContainText("Short follow up");
  await expect(worked(page)).toHaveCount(2, { timeout: 20000 });
});
