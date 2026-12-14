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

test("the sidebar opens when the first conversation arrives during a press", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 820 });
  const pressed = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage(async (data) => {
      if (JSON.parse(String(data)).result?.env_seq != null) await pressed.promise;
      route.send(data);
    });
  });
  await page.goto("/");
  await expect(page.getByTestId("new-thread")).toBeVisible();
  await page.getByTestId("open-drawer").hover();
  await page.mouse.down();
  pressed.resolve();
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await page.mouse.up();
  const drawer = page.getByTestId("drawer");
  await expect(drawer).toBeVisible();
  await drawer.getByTestId("nav-settings").click();
  await expect(page.getByTestId("settings-search")).toBeVisible();
});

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

test("a sidebar preview fits the title and metadata in two lines and yields to row actions", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 760, height: 560 });
  await page.goto("/");
  await start(page, "Preview the parser output");
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-rename").click();
  const title = `Review the parser output for ${"unbroken".repeat(12)} and check the final result`;
  const input = page.getByTestId("thread-title-input").locator("input");
  await input.fill(title);
  await input.press("Enter");
  const row = page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });
  await row.hover();
  const preview = page.getByText(/Fake Agent · tools/).filter({ visible: true });
  await expect(preview).toBeVisible();
  await expect(page.getByText(/final result$/).filter({ visible: true })).toHaveCount(0);
  const text = page.getByTestId("hint-text");
  await expect(text).toContainText("Review the parser output");
  await expect(text).toContainText("…");
  expect((await text.boundingBox())!.height).toBeLessThanOrEqual(38);
  await page.screenshot({ path: testInfo.outputPath("sidebar.png") });
  await row.getByTestId(/^thread-archive-/).hover();
  await expect(page.getByText("Archive", { exact: true })).toBeVisible();
  await expect(preview).toBeHidden();
  await page.screenshot({ path: testInfo.outputPath("archive.png") });
  await row.hover();
  await expect(preview).toBeVisible();
  await row.click({ button: "right" });
  await expect(page.getByTestId("thread-menu-rename")).toBeVisible();
  await expect(preview).toBeHidden();
});
