import { expect, test, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { scenarioTest } from "./scenarios";

async function centre(page: Page, name: string | RegExp) {
  const box = await page.getByTestId(name).first().boundingBox();
  if (!box) throw new Error(`Missing ${name}`);
  return box.x + box.width / 2;
}

scenarioTest("sidebar buttons share their columns with the title bar", async ({ page, startChat }) => {
  await startChat("steer", "Keep the sidebar columns");
  await page.getByTestId(/^workspace-prj_/).first().hover();
  const columns = [await centre(page, "toggle-sidebar"), await centre(page, "nav-back"), await centre(page, "nav-forward")];
  expect(columns[1] - columns[0]).toBe(28);
  expect(columns[2] - columns[1]).toBe(28);
  await expect.poll(() => centre(page, "sidebar-options")).toBe(columns[1]);
  await expect.poll(() => centre(page, "nav-add-project")).toBe(columns[2]);
  await expect.poll(() => centre(page, /^workspace-more-menu-prj_/)).toBe(columns[1]);
  await expect.poll(() => centre(page, /^workspace-new-prj_/)).toBe(columns[2]);
  await expect.poll(() => centre(page, /^glyph-thr_/)).toBe(await centre(page, "nav-settings"));
});

scenarioTest("the title bar, the rail and panel toolbars share one right line", async ({ page, startChat }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  await startChat("steer", "Keep the right line");
  const line = await centre(page, "toggle-workbench");
  const sidebar = (await page.getByTestId("sidebar").boundingBox())!;
  expect(1800 - line).toBe(22);
  await expect.poll(async () => sidebar.x + sidebar.width - await centre(page, "nav-forward")).toBe(22);
  await expect.poll(() => centre(page, "tools-expand")).toBe(line);
  await expect.poll(() => centre(page, "details-files")).toBe(line);
  await page.getByTestId("details-files").click();
  await expect(page.getByTestId("files-collapse")).toBeVisible();
  await expect.poll(() => centre(page, "close-workbench")).toBe(line);
  await expect.poll(() => centre(page, "files-collapse")).toBe(line);
  await expect.poll(() => centre(page, "files-refresh")).toBe(await centre(page, "maximize-workbench"));
});

test("the files panel keeps folders, files, search and text on the panel lines", async ({ page }) => {
  await openSeededThread(page);
  await page.getByTestId("details-files").click();
  const panel = (await page.getByTestId("files-panel").boundingBox())!;
  const left = async (name: string, text: string) => (await page.getByTestId(name).getByText(text, { exact: true }).boundingBox())!.x - panel.x;
  const input = page.getByTestId("files-filter").getByRole("textbox");
  await expect.poll(async () => await centre(page, "files-back") - panel.x).toBe(24);
  await expect.poll(async () => (await input.boundingBox())?.x - panel.x).toBe(40);
  await expect.poll(() => left("file-dir-src", "src")).toBe(40);
  await expect.poll(() => left("file-tree-README.md", "README.md")).toBe(40);
  await page.getByTestId("file-dir-src").click();
  await expect.poll(() => left("file-tree-src/parser.rs", "parser.rs")).toBe(56);
  await input.fill("README");
  await expect.poll(() => left("file-hit-README.md", "README.md")).toBe(40);
  await page.getByTestId("file-hit-README.md").click();
  const text = page.getByTestId("file-markdown");
  await expect(text).toBeVisible();
  const [frame, heading] = [(await text.boundingBox())!, (await text.getByText("Grove", { exact: true }).boundingBox())!];
  expect(heading.x - frame.x).toBe(16);
});

for (const { covering, width } of [{ covering: true, width: 900 }, { covering: false, width: 1440 }]) {
  test(`the expanded tools panel ${covering ? "fades the chat it covers" : "sits beside the chat"} without moving its button`, async ({ page }) => {
    await page.setViewportSize({ width, height: 760 });
    await openSeededThread(page);
    const box = async (name: string) => (await page.getByTestId(name).boundingBox())!;
    const veil = page.getByTestId("tools-veil");
    const toggle = await box("tools-expand");
    expect(toggle.x + toggle.width).toBe(width - 8);
    await expect(veil).toHaveCSS("opacity", "0");
    await page.getByTestId("tools-expand").click();
    await expect.poll(() => box("tools-collapse")).toEqual(toggle);
    const row = await box("tools-row-files");
    expect(row.x + row.width).toBe(width - 8);
    await expect(veil).toHaveCSS("opacity", covering ? "1" : "0");
    if (covering) {
      const shade = await box("tools-veil");
      const composer = await box("composer-bar");
      const surface = await box("tools-surface");
      expect(shade.x + shade.width).toBe(width - 8);
      expect(shade.y + shade.height).toBeLessThanOrEqual(composer.y);
      expect(surface.y + surface.height).toBeLessThanOrEqual(composer.y);
      await page.getByTestId("tools-collapse").click();
      await expect(page.getByTestId("tools-surface")).toHaveCount(0);
      await expect(veil).toHaveCSS("opacity", "0");
    } else {
      const composer = await box("composer-bar");
      expect(composer.x + composer.width).toBeLessThanOrEqual(row.x);
    }
  });
}

test("settings headers end on the line of the arrows below them", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-agents").click();
  const arrow = page.getByTestId("provider-add").locator("img").last();
  const box = (await arrow.boundingBox())!;
  await expect.poll(() => centre(page, "providers-check-all")).toBe(box.x + box.width / 2);
});

test("a menu's corner stays concentric with its rows", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("sidebar-options").click();
  const menu = page.getByRole("menu").first();
  await expect(menu).toBeVisible();
  const { inset, outer, inner } = await menu.evaluate((surface) => {
    const row = surface.querySelector('[role^="menuitem"]');
    if (!row) throw new Error("Missing menu row");
    return {
      inset: row.getBoundingClientRect().x - surface.getBoundingClientRect().x,
      outer: parseFloat(getComputedStyle(surface).borderTopLeftRadius),
      inner: parseFloat(getComputedStyle(row).borderTopLeftRadius),
    };
  });
  expect(inset).toBe(4);
  expect(inner / outer).toBeCloseTo((12 - inset) / 12, 2);
});
