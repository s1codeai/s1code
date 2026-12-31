import { expect, test } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { scenarioTest, sendImages } from "./scenarios";

for (const { form, width } of [{ form: "docked", width: 1440 }, { form: "covering", width: 900 }]) {
  test(`a ${form} tools panel ignores presses elsewhere and makes way for the right panel`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await openSeededThread(page);
    const id = (name: string) => page.getByTestId(name).filter({ visible: true });
    const panel = id("tools-surface");
    await id("tools-expand").click();
    await expect(id("tools-veil")).toHaveCSS("opacity", form === "covering" ? "1" : "0");
    await id("composer-input").click();
    await id("thread-title").click();
    await expect(panel).toBeVisible();
    await id("nav-settings").click();
    await expect(id("settings-back")).toBeVisible();
    await expect(panel).toHaveCount(0);
    await id("settings-back").click();
    await expect(panel).toBeVisible();

    await id("tools-row-files").click();
    await expect(id("files-panel")).toBeVisible();
    await expect(panel).toHaveCount(0);
    await expect(id("details-card")).toHaveCount(form === "docked" ? 1 : 0);
    await expect(id("toggle-details")).toHaveCount(form === "docked" ? 1 : 0);
    await id("close-workbench").click();
    await expect(form === "docked" ? panel : id("details-card")).toBeVisible();
  });
}

scenarioTest("an enlarged image stays open while another pane is used and leaves its keys alone", async ({ page, startChat }) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  await startChat("attach", "Compare images with files");
  const id = (name: string) => page.getByTestId(name).filter({ visible: true });
  const thumbnail = await sendImages(page, { "one.png": [800, 600], "two.png": [600, 800] });
  await id("details-files").click();
  await expect(id("files-panel")).toBeVisible();
  await thumbnail.click();
  const count = id("result-page");
  await expect(count).toHaveText("1 / 2");

  await id("file-dir-docs").click();
  await expect(id("file-tree-docs/report.html")).toBeVisible();
  await expect(count).toHaveText("1 / 2");
  await page.keyboard.press("ArrowRight");
  await expect(count).toHaveText("2 / 2");

  const filter = id("files-filter").getByRole("textbox");
  await filter.click();
  await page.keyboard.type("report");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.type("x");
  await expect(filter).toHaveValue("reporxt");
  await page.keyboard.press("Escape");
  await expect(count).toHaveText("2 / 2");

  await id("sidebar").getByRole("button", { name: "Compare images with files", exact: true }).click();
  await expect(count).toHaveCount(0);
  await thumbnail.click();
  await expect(count).toHaveText("1 / 2");
  await id("result-backdrop").click({ position: { x: 6, y: 300 } });
  await expect(count).toHaveCount(0);
});

test("a dialog closes on a press outside it only while nothing would be lost", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  const dialog = id("add-project");
  await id("nav-add-project").click();
  await expect(dialog).toBeVisible();
  await page.mouse.click(6, 6);
  await expect(dialog).toHaveCount(0);

  await id("nav-add-project").click();
  await id("add-project-source-blank").click();
  await id("add-project-name").getByRole("textbox").fill("half typed");
  await page.mouse.click(6, 6);
  await expect(id("add-project-name").getByRole("textbox")).toHaveValue("half typed");
  await id("add-project-name").getByRole("textbox").fill("");
  await page.mouse.click(6, 6);
  await expect(dialog).toHaveCount(0);

  await id("nav-add-project").click();
  await id("add-project-source-blank").click();
  await id("add-project-name").getByRole("textbox").fill("half typed");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
});
