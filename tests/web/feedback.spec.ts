import { expect, test } from "@playwright/test";

test("About copies diagnostics in place without a runtime error", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-about").click();
  const copy = page.getByTestId("about-copy");
  await expect(copy).toBeVisible();
  await copy.click();
  await expect(copy).toHaveAccessibleName("Copied");
  expect(errors).toEqual([]);
});

test("Web shows provider versions without offering a desktop install", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  const update = id("sidebar-updates");
  await expect(id("sidebar-updates-badge")).toBeVisible();
  await expect(update).toHaveText("");
  await expect(update).toHaveAccessibleName(/Update/);
  const sidebar = await id("sidebar").boundingBox();
  const settings = await id("nav-settings").boundingBox();
  const button = await update.boundingBox();
  if (!sidebar || !settings || !button) throw new Error("Missing sidebar controls");
  expect(button.y).toBeCloseTo(settings.y);
  expect(button.width).toBeCloseTo(settings.width);
  expect(sidebar.x + sidebar.width - button.x - button.width).toBeCloseTo(settings.x - sidebar.x);
  await update.click();
  const notice = id("updates-notice-popover");
  await expect(notice).toContainText("Fake Agent");
  await expect(notice).toContainText("1.0.0 → 1.1.0");
  await expect(notice).not.toContainText("s1code");
  await expect(id("updates-notice-start")).toBeEnabled({ timeout: 20000 });
  await expect(id("updates-dialog")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(notice).toHaveCount(0);
  await id("nav-settings").click();
  await id("settings-nav-providers").click();
  await expect(id("agents-update-all")).toBeEnabled();
});
