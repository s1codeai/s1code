import { expect, test, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { pickScenario } from "./scenarios";

const worked = (page: Page) => page.getByTestId("conversation").getByTestId("worked").filter({ visible: true });

async function start(page: Page, prompt: string) {
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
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

test("thread clicks acknowledge the pointer until it moves and keep nested actions available", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const parent = await openSeededThread(page);
  await expect(parent).toHaveCSS("cursor", "default");
  const fold = parent.getByTestId(/^thread-fold-/);
  await expect(fold).toHaveCSS("cursor", "pointer");
  const child = page.getByTestId("sidebar").getByRole("button", { name: "Verify sidebar interactions", exact: true });
  await child.hover();
  await expect(child).toHaveCSS("cursor", "pointer");
  const bounds = await child.boundingBox();
  if (!bounds) throw new Error("Expected a visible child thread");
  const x = bounds.x + bounds.width / 2;
  const y = bounds.y + bounds.height / 2;
  await page.mouse.down();
  await page.mouse.move(x, y + bounds.height * 2);
  await page.mouse.up();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await page.mouse.move(x, y);
  await expect(child).toHaveCSS("cursor", "pointer");
  await page.mouse.click(x, y);
  await expect(page.getByTestId("side-chat-title")).toContainText("Verify sidebar interactions");
  await expect(child).toHaveCSS("cursor", "default");
  const archive = child.getByTestId(/^thread-archive-/);
  await expect(archive).toHaveCSS("cursor", "pointer");
  await page.mouse.move(x + 1, y);
  await expect(child).toHaveCSS("cursor", "default");
  await page.mouse.move(x + 3, y);
  await expect(child).toHaveCSS("cursor", "pointer");
  await page.getByTestId("close-workbench").click();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
  await child.focus();
  await expect(archive).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(archive).toBeFocused();
  await child.press("Enter");
  await expect(page.getByTestId("side-chat")).toBeVisible();
  await expect(child).toHaveCSS("cursor", "pointer");
  await page.getByTestId("close-workbench").click();
  await expect(page.getByTestId("side-chat")).toHaveCount(0);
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
