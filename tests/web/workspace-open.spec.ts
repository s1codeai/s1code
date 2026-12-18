import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { expect, test } from "@playwright/test";

test("opening a trimmed folder path keeps a long workspace name and shortcut inside the drawer tooltip", async ({ page }, testInfo) => {
  const folder = mkdtempSync(join(tmpdir(), `s1-open-${"workspace".repeat(8)}-`));
  try {
    await page.goto("/");
    const sidebar = page.getByTestId("sidebar");
    await sidebar.getByTestId("nav-add-project").click();
    const dialog = page.getByTestId("add-project");
    const path = dialog.getByTestId("add-project-search").getByRole("textbox");
    await expect(path).toBeFocused();

    await path.fill(join(folder, "missing"));
    await expect(dialog.getByTestId("add-project-create")).toContainText("New project “missing”");

    await path.fill(`  ${folder}/  `);
    await expect(dialog.getByTestId("add-project-here")).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(dialog).toBeHidden();
    const workspace = sidebar.getByRole("button", { name: basename(folder), exact: true });
    await expect(workspace).toBeVisible();
    await page.setViewportSize({ width: 300, height: 560 });
    await page.getByTestId("open-drawer").click();
    await workspace.getByTestId(/^workspace-new-/).hover();
    const text = page.getByTestId("hint-text");
    await expect(text).toContainText("New chat");
    await expect(text).toContainText("s1-open-");
    await expect(page.getByText(/^N$/i)).toBeInViewport({ ratio: 1 });
    await expect(text).toContainText("…");
    expect((await text.boundingBox())!.height).toBeLessThanOrEqual(38);
    await page.screenshot({ path: testInfo.outputPath("drawer.png") });
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("the web client creates a Git project from Add project", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-add-project").click();
  const dialog = page.getByTestId("add-project");
  await dialog.getByTestId("add-project-search").getByRole("textbox").fill("Web parser");
  await dialog.getByTestId("add-project-create").click();
  await expect(dialog).toBeHidden();
  await expect(page.getByTestId("sidebar").getByRole("button", { name: "Web parser", exact: true })).toBeVisible();
});
