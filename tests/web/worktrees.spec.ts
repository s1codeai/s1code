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

test("cancelling worktree removal after deleting its thread preserves the checkout", async ({ page }) => {
  await page.goto("/");
  const title = "Preserve this worktree after deletion";
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByPlaceholder("Search test scenarios…").fill("profile");
  await page.getByTestId("model-profile").click();
  await page.locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  await expect(page.getByText(/"profile":"fake"/).filter({ visible: true }).last()).toBeVisible();
  const row = page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-move-worktree").click();
  await page.getByTestId("confirm-accept").click();
  const indicator = row.getByTestId(/^thread-worktree-/);
  await expect(indicator).toBeVisible();
  await indicator.hover();
  await expect(page.getByText(/worktrees\/repo\//).filter({ visible: true }).first()).toBeVisible();
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-delete").click();
  await page.getByTestId("confirm-accept").click();
  const dialog = page.getByRole("alertdialog", { name: "Also remove the worktree?" });
  await expect(dialog).toBeVisible();
  const path = (await dialog.getByTestId("confirm-target").innerText()).replaceAll("\n", "");
  await dialog.getByTestId("confirm-cancel").click();
  await expect(indicator).toHaveCount(0);
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-workspaces").click();
  await expect(page.getByTestId(`managed-worktree-${path}`)).toBeVisible();
});
