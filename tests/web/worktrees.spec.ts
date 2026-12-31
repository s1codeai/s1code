import { expect, test, type Page } from "@playwright/test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { git, type Snapshot } from "./checkout";
import { call } from "./daemon";
import { chooseScenario, clickAndWaitForHistory, pickScenario } from "./scenarios";

async function openWorktrees(page: Page) {
  await page.getByTestId("nav-search").click();
  const search = page.getByRole("textbox", { name: "Search", exact: true });
  await search.fill("Worktrees");
  await page.getByRole("option", { name: "Worktrees", exact: true }).click();
}

test("Worktrees is reachable from search and a cleanup rule keeps the days it shows", async ({ page }) => {
  await page.goto("/");
  await openWorktrees(page);
  const id = (key: string) => page.getByTestId(key);
  await expect(id("settings-managed-worktrees")).toBeVisible();
  await expect(id("worktree-storage-overview")).toBeVisible({ timeout: 15000 });
  await id("settings-subpage-back").click();
  await expect(id("worktrees-location")).toBeVisible();
  await expect(id("worktree-cleanup-auto")).toBeChecked();
  const unused = id("worktree-cleanup-after-days");
  const openRules = async () => {
    await id("nav-settings").click();
    await id("settings-nav-worktrees").click();
    await id("worktree-cleanup-rules").click();
  };
  const choose = async (value: string, label: string) => {
    await unused.click();
    await clickAndWaitForHistory(id(`worktree-cleanup-after-days-${value}`));
    await expect(unused).toHaveText(label);
  };
  await id("worktree-cleanup-rules").click();
  await expect(unused).toHaveText("Never");
  await choose("90", "After 90 days");
  await page.reload();
  await openRules();
  await expect(unused).toHaveText("After 90 days");
  await choose("never", "Never");
  await page.reload();
  await openRules();
  await expect(unused).toHaveText("Never");
});

test("cancelling worktree removal after deleting its thread preserves the checkout", async ({ page, baseURL }, testInfo) => {
  const origin = baseURL ?? "";
  const settings = await call<{ worktree_cleanup: object }>(origin, "settings.get");
  const rules = settings.result?.worktree_cleanup;
  const setAutomatic = async (auto: boolean) =>
    expect((await call(origin, "settings.update", { worktree_cleanup: { ...rules, auto } })).ok).toBe(true);
  await setAutomatic(false);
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
  await expect(page.getByTestId("stop")).toHaveCount(0);
  await page.getByTestId("thread-title").click({ button: "right" });
  await page.getByTestId("thread-menu-move").click();
  await page.getByTestId("thread-menu-move-worktree").click();
  await page.getByTestId("confirm-accept").click();
  await expect(page.getByTestId("confirm-dialog")).toHaveCount(0);
  await row.hover();
  const hint = page.getByTestId("hint-text");
  await expect(hint.getByTestId("thread-hint-detail")).toContainText("Clean");
  await expect(row.getByTestId(/^thread-pull-requests-/)).toHaveCount(0);
  await expect.poll(async () => (await hint.boundingBox())?.height).toBeLessThanOrEqual(38);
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
  await setAutomatic(true);
});

test("the new chat strip switches the checkout branch and the Worktree toggle picks a base from searchable refs", async ({ page }) => {
  const checkout = 20000;
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  const toggle = page.getByTestId("new-worktree-toggle");
  const branch = page.getByTestId("new-branch-menu");
  const picker = page.getByTestId("new-branch-picker");
  const pick = async (name: string) => {
    await picker.getByRole("textbox").fill(name);
    await picker.getByTestId(`branch-picker-ref-${name}`).first().click();
  };
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await expect(branch).toHaveText("main");
  await branch.click();
  await expect(picker.getByTestId("branch-picker-ref-main").first()).toContainText("current");
  const [box, anchor] = await Promise.all([picker.boundingBox(), branch.boundingBox()]);
  expect(Math.round(anchor!.y - box!.y - box!.height)).toBe(9);
  await expect(page.getByTestId("new-worktree-origin")).toHaveCount(0);
  await pick("alternate");
  await expect(picker).toHaveCount(0, { timeout: checkout });
  await expect(branch).toHaveText("alternate");
  await expect(page.getByTestId("new-git-loading")).toHaveCount(0);
  await expect(toggle).toBeVisible();
  await branch.click();
  await pick("main");
  await expect(branch).toHaveText("main", { timeout: checkout });

  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  await expect(branch).toHaveText(/^(origin\/)?main( \(latest\))?$/);
  await branch.click();
  await pick("alternate");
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
    await chooseScenario(page, "markdown");
    await page.getByTestId("new-input").locator("textarea").fill("Work in the other checkout");
    await page.getByTestId("new-send").click();
    await expect(page.getByTestId("copy-answer")).toBeVisible();
    const startFrom = async (name: string) => {
      await page.getByTestId("composer-branch-picker").click();
      await page.getByTestId(`branch-picker-ref-${name}`).filter({ visible: true }).first().click({ button: "right" });
      await page.getByTestId("branch-new-chat").click();
      await expect(branch).toHaveText(name);
    };
    await startFrom("web/existing");
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    await page.getByTestId("nav-back").click();
    await startFrom("main");
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
  } finally {
    git(root, "worktree", "remove", "--force", path);
    git(root, "branch", "-D", "web/existing");
    rmSync(place, { recursive: true, force: true });
  }
});
