import { expect, test } from "@playwright/test";

test("Worktrees is reachable from search and retention stays off until the days are saved", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-search").click();
  const search = page.getByRole("textbox", { name: "Search", exact: true });
  await search.fill("Worktrees");
  await page.getByRole("option", { name: "Worktrees", exact: true }).click();

  await expect(page.getByTestId("settings-managed-worktrees")).toBeVisible();
  await expect(page.getByTestId("worktrees-location")).toBeVisible();
  await expect(page.getByTestId("worktree-storage-overview")).toBeVisible();
  await expect(page.getByTestId("worktree-cleanup-run")).toBeDisabled();
  const retention = page.getByTestId("worktree-cleanup-enable-inactive");
  const days = page.getByTestId("worktree-cleanup-after-days");
  await expect(days).toHaveCount(0);
  await retention.click();
  await expect(days).toBeVisible();
  await retention.click();
  await expect(days).toHaveCount(0);

  const advanced = page.getByTestId("worktree-cleanup-advanced");
  await advanced.click();
  await expect(page.getByText("Delete settled worktrees", { exact: true })).toBeVisible();
});
