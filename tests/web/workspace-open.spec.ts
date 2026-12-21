import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { expect, test } from "@playwright/test";
import { call } from "./daemon";

test("opening a trimmed folder path keeps a long workspace name and shortcut inside the drawer tooltip", async ({ page }, testInfo) => {
  const folder = mkdtempSync(join(tmpdir(), `s1-open-${"workspace".repeat(8)}-`));
  try {
    await page.goto("/");
    const sidebar = page.getByTestId("sidebar");
    await sidebar.getByTestId("nav-add-project").click();
    const dialog = page.getByTestId("add-project");
    await dialog.getByTestId("add-project-folder").click();
    const path = dialog.getByTestId("folder-chooser-search").getByRole("textbox");
    await expect(path).toBeFocused();

    await path.fill(join(folder, "missing"));
    await expect(dialog.getByText("No matching folders")).toBeVisible();

    await path.fill(`  ${folder}/  `);
    await expect(dialog.getByTestId("folder-chooser-target")).toContainText(folder.slice(-6));
    await page.keyboard.press("ControlOrMeta+Enter");
    await expect(dialog.getByTestId("add-project-folder")).toHaveAccessibleName(folder);
    await expect(dialog.getByTestId("add-project-name").getByRole("textbox")).toHaveValue(basename(folder));
    await page.keyboard.press("ControlOrMeta+Enter");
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

test("the web client creates a Git project with an extra folder from Add project", async ({ page, baseURL }) => {
  const extra = mkdtempSync(join(tmpdir(), "s1-extra-"));
  try {
    await page.goto("/");
    await page.getByTestId("nav-add-project").click();
    const dialog = page.getByTestId("add-project");
    await dialog.getByTestId("add-project-source-blank").click();
    await dialog.getByTestId("add-project-name").getByRole("textbox").fill("Web parser");
    await expect(dialog.getByTestId("add-project-leaf").getByRole("textbox")).toHaveValue("Web-parser");
    await dialog.getByTestId("add-project-extra-add").click();
    await dialog.getByTestId("folder-chooser-search").getByRole("textbox").fill(`${extra}/`);
    await expect(dialog.getByTestId("folder-chooser-target")).toContainText(basename(extra));
    await page.keyboard.press("ControlOrMeta+Enter");
    await expect(dialog.getByTestId("add-project-extra-0")).toContainText(basename(extra));
    await dialog.getByTestId("add-project-submit").click();
    await expect(dialog).toBeHidden();
    await expect(page.getByTestId("sidebar").getByRole("button", { name: "Web parser", exact: true })).toBeVisible();
    const snapshot = await call<{ projects: { name: string; tracked_folders?: { path: string; name: string }[] }[] }>(baseURL ?? "", "env.subscribe");
    const folders = snapshot.result?.projects.find(({ name }) => name === "Web parser")?.tracked_folders ?? [];
    expect(folders.map(({ path, name }) => [basename(path), name])).toEqual([[basename(extra), basename(extra)]]);
  } finally {
    rmSync(extra, { recursive: true, force: true });
  }
});
