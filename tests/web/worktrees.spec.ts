import { expect, test, type Page } from "@playwright/test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { git, type Snapshot } from "./checkout";
import { call } from "./daemon";
import { pickScenario } from "./scenarios";

async function openWorktrees(page: Page) {
  await page.getByTestId("nav-search").click();
  const search = page.getByRole("textbox", { name: "Search", exact: true });
  await search.fill("Worktrees");
  await page.getByRole("option", { name: "Worktrees", exact: true }).click();
}

test("Worktrees is reachable from search and a retention switch saves the days it shows", async ({ page }) => {
  await page.goto("/");
  await openWorktrees(page);

  await expect(page.getByTestId("settings-managed-worktrees")).toBeVisible();
  await expect(page.getByTestId("worktrees-location")).toBeVisible();
  await expect(page.getByTestId("worktree-storage-overview")).toBeVisible();
  await expect(page.getByTestId("worktree-cleanup-run")).toBeDisabled();
  const retention = page.getByTestId("worktree-cleanup-enable-inactive");
  const days = page.getByTestId("worktree-cleanup-after-days");
  const daysInput = days.locator("input");
  await expect(days).toHaveCount(0);
  await retention.click();
  await expect(daysInput).toHaveValue("8");
  await page.reload();
  await openWorktrees(page);
  await expect(daysInput).toHaveValue("8");
  await daysInput.fill("90");
  await daysInput.press("Enter");
  await page.getByTestId("settings-back").click();
  await openWorktrees(page);
  await expect(daysInput).toHaveValue("90");
  await page.reload();
  await openWorktrees(page);
  await expect(daysInput).toHaveValue("90");
  await retention.click();
  await expect(days).toHaveCount(0);
  await page.reload();
  await openWorktrees(page);
  await expect(retention).toBeVisible();
  await expect(days).toHaveCount(0);

  const advanced = page.getByTestId("worktree-cleanup-advanced");
  await advanced.click();
  await expect(page.getByText("Delete worktrees of done chats", { exact: true })).toBeVisible();
});

test("cancelling worktree removal after deleting its thread preserves the checkout", async ({ page, baseURL }, testInfo) => {
  await page.goto("/");
  const title = "Preserve this worktree after deletion";
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, "profile");
  await page.locator("textarea").fill(title);
  await page.getByTestId("new-send").click();
  await expect(page.getByText(/"profile":"fake"/).filter({ visible: true }).last()).toBeVisible();
  const row = page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-move-worktree").click();
  await page.getByTestId("confirm-accept").click();
  await row.hover();
  const hint = page.getByTestId("hint-text");
  await expect(hint.getByTestId("thread-hint-detail")).toContainText("Clean");
  await expect(row.getByTestId(/^thread-pull-requests-/)).toHaveCount(0);
  expect((await hint.boundingBox())!.height).toBeLessThanOrEqual(38);
  await page.screenshot({ path: testInfo.outputPath("worktree.png") });
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-delete").click();
  await page.getByTestId("confirm-accept").click();
  const dialog = page.getByRole("alertdialog", { name: "Also remove the worktree?" });
  await expect(dialog).toBeVisible();
  const path = (await dialog.getByTestId("confirm-target").innerText()).replaceAll("\n", "");
  await dialog.getByTestId("confirm-cancel").click();
  await expect(row).toHaveCount(0);
  const managed = await call<{ worktrees: { path: string }[] }>(baseURL ?? "", "worktree.list");
  expect(managed.result?.worktrees.map((entry) => entry.path)).toContain(path);
  expect(existsSync(path)).toBe(true);
});

test("the new chat strip switches the checkout branch and the Worktree toggle picks a base from searchable refs", async ({ page }) => {
  const checkout = 20000;
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  const toggle = page.getByTestId("new-worktree-toggle");
  const branch = page.getByTestId("new-branch-menu");
  const picker = page.getByTestId("new-branch-picker");
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(branch).toHaveText("main");
  await branch.click();
  await expect(picker.getByTestId("branch-picker-ref-main").first()).toContainText("current");
  const [box, anchor] = await Promise.all([picker.boundingBox(), branch.boundingBox()]);
  expect(Math.round(anchor!.y - box!.y - box!.height)).toBe(9);
  await expect(page.getByTestId("new-worktree-origin")).toHaveCount(0);
  await picker.getByTestId("branch-picker-ref-alternate").first().click();
  await expect(picker).toHaveCount(0, { timeout: checkout });
  await expect(branch).toHaveText("alternate");
  await expect(page.getByTestId("new-git-loading")).toHaveCount(0);
  await expect(toggle).toBeVisible();
  await branch.click();
  await picker.getByTestId("branch-picker-ref-main").first().click();
  await expect(branch).toHaveText("main", { timeout: checkout });

  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(branch).toHaveText(/^(origin\/)?main( \(latest\))?$/);
  await branch.click();
  await picker.getByTestId("branch-picker-ref-alternate").first().click();
  await expect(branch).toHaveText(/^(origin\/)?alternate( \(latest\))?$/);
  await branch.click();
  const origin = page.getByTestId("new-worktree-origin");
  await expect(origin).toBeVisible();
  const before = await branch.innerText();
  await origin.click();
  await expect(branch).not.toHaveText(before);
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(branch).toHaveText("main");
});

test("picking a branch that lives in another worktree turns the Worktree toggle on for that worktree", async ({ page, baseURL }) => {
  const snapshot = await call<Snapshot>(baseURL ?? "", "env.subscribe");
  const root = snapshot.result?.projects.find((project) => project.workspace_root.endsWith("/repo"))?.workspace_root;
  if (!root) throw new Error("no repo project");
  const place = mkdtempSync(join(tmpdir(), "s1-existing-"));
  const path = join(place, "existing");
  git(root, "worktree", "add", "-b", "web/existing", path, "main");
  try {
    await page.goto("/");
    await page.getByTestId("nav-new").click();
    const toggle = page.getByTestId("new-worktree-toggle");
    const branch = page.getByTestId("new-branch-menu");
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await branch.click();
    const picker = page.getByTestId("new-branch-picker");
    await picker.getByRole("textbox").fill("web/existing");
    const row = picker.getByTestId("branch-picker-ref-web/existing").first();
    await expect(row).toContainText("Worktree");
    await row.click();
    await expect(picker).toHaveCount(0);
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    await expect(branch).toHaveText("web/existing");
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await expect(branch).toHaveText("main");
  } finally {
    git(root, "worktree", "remove", "--force", path);
    git(root, "branch", "-D", "web/existing");
    rmSync(place, { recursive: true, force: true });
  }
});
