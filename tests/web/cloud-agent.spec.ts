import { expect, test } from "@playwright/test";
import { chooseScenario } from "./scenarios";

test("a cloud task looks like a subagent with a cloud beside its agent", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, "delegate-cloud");
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("permission-menu").filter({ visible: true }).click();
  await page.getByTestId("permission-fullAccess").click();
  await expect(page.getByTestId("permission-fullAccess")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("picker-panel")).toBeHidden();
  await page.getByTestId("new-input").locator("textarea").fill("Test every connection in the cloud");
  await page.getByTestId("new-send").click();

  const transcript = page.getByTestId("conversation");
  const task = (title: string) => transcript.getByRole("link", { name: title });
  const cloud = page.getByRole("img", { name: "Runs in the cloud" });
  await expect(task("Connection test on Windows").locator(cloud)).toBeVisible({ timeout: 20000 });
  await expect(task("Connection test on Windows")).toHaveAccessibleName(/Runs in the cloud/);
  await expect(task("Connection test on macOS").locator(cloud)).toBeVisible();
  await expect(task("Review the connection code")).toBeVisible();
  await expect(task("Review the connection code").locator(cloud)).toHaveCount(0);

  await task("Connection test on Windows").click();
  const panel = page.getByTestId("side-chat");
  await expect(panel.getByTestId("side-chat-title")).toHaveText("Connection test on Windows");
  await expect(panel.getByTestId("side-chat-cloud")).toBeVisible();
  await panel.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(panel).toContainText("The cloud agent keeps running");
});
