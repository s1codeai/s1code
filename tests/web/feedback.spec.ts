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
