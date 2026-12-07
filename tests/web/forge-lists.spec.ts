import { expect, test } from "@playwright/test";

test("GitHub pages read daemon workspaces in the browser", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await page.getByTestId("nav-search").click();
  const palette = page.getByTestId("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("Issues");
  await palette.getByText("Issues", { exact: true }).click();
  await expect(page.getByTestId("forge-page-issues")).toBeVisible();
  await expect(page.getByTestId("forge-empty-trackers")).toHaveText(/No trackers to read/);
  await page.getByTestId("forge-back").click();
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await expect(page.getByTestId("forge-page-issues")).toHaveCount(0);
});
