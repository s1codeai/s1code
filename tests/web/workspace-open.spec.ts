import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { expect, test } from "@playwright/test";

test("the web client opens a workspace from a typed folder path with the spaces around it trimmed", async ({ page }) => {
  const folder = mkdtempSync(join(tmpdir(), "s1-open-"));
  try {
    await page.goto("/");
    const sidebar = page.getByTestId("sidebar");
    await sidebar.getByRole("button", { name: "Add project", exact: true }).click();
    await page.getByTestId("project-open-folder").click();
    const dialog = page.getByTestId("folder-prompt");
    const path = dialog.getByTestId("folder-prompt-path").locator("input");
    await expect(path).toBeFocused();
    await expect(dialog.getByTestId("folder-prompt-open")).toBeDisabled();

    await path.fill(join(folder, "missing"));
    await page.keyboard.press("Enter");
    await expect(dialog.getByTestId("folder-prompt-error")).toHaveText("No folder at that path");
    await expect(dialog).toBeVisible();

    await path.fill(`  ${folder}  `);
    await dialog.getByTestId("folder-prompt-open").click();
    await expect(dialog).toBeHidden();
    await expect(sidebar.getByRole("button", { name: basename(folder), exact: true })).toBeVisible();
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
