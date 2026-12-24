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
  expect(await centre(page, "sidebar-options")).toBe(columns[1]);
  expect(await centre(page, "nav-add-project")).toBe(columns[2]);
  expect(await centre(page, /^workspace-more-menu-prj_/)).toBe(columns[1]);
  expect(await centre(page, /^workspace-new-prj_/)).toBe(columns[2]);
  expect(await centre(page, /^glyph-thr_/)).toBe(await centre(page, "nav-settings"));
});

scenarioTest("the title bar, the rail and panel toolbars share one right line", async ({ page, startChat }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  await startChat("steer", "Keep the right line");
  const line = await centre(page, "toggle-workbench");
  const sidebar = (await page.getByTestId("sidebar").boundingBox())!;
  expect(1800 - line).toBe(22);
  expect(sidebar.x + sidebar.width - await centre(page, "nav-forward")).toBe(22);
  expect(await centre(page, "tools-expand")).toBe(line);
  expect(await centre(page, "details-files")).toBe(line);
  await page.getByTestId("details-files").click();
  await expect(page.getByTestId("files-collapse")).toBeVisible();
  expect(await centre(page, "close-workbench")).toBe(line);
  expect(await centre(page, "files-collapse")).toBe(line);
  expect(await centre(page, "files-refresh")).toBe(await centre(page, "maximize-workbench"));
});

for (const { covering, width } of [{ covering: true, width: 900 }, { covering: false, width: 1440 }]) {
  test(`the expanded tools panel ${covering ? "fades the chat it covers" : "sits beside the chat"} without moving its button`, async ({ page }) => {
    await page.setViewportSize({ width, height: 760 });
    await openSeededThread(page);
    const box = async (name: string) => (await page.getByTestId(name).boundingBox())!;
    const veil = page.getByTestId("tools-veil-chat");
    const toggle = await box("tools-expand");
    expect(toggle.x + toggle.width).toBe(width - 8);
    await expect(veil).toHaveCSS("opacity", "0");
    await page.getByTestId("tools-expand").click();
    expect(await box("tools-collapse")).toEqual(toggle);
    const row = await box("tools-row-files");
    expect(row.x + row.width).toBe(width - 8);
    await expect(veil).toHaveCSS("opacity", covering ? "1" : "0");
    if (covering) {
      const shade = await box("tools-veil-chat");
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

test("a panel over a narrow maximized workbench fades it up to the window edge", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 760 });
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-files").click();
  await page.getByTestId("maximize-workbench").click();
  await page.getByTestId("workbench").getByTestId("toggle-details").click();
  await page.getByTestId("tools-expand").click();
  const veil = page.getByTestId("tools-veil-workbench");
  await expect(veil).toHaveCSS("opacity", "1");
  const shade = (await veil.boundingBox())!;
  const tabs = (await page.getByTestId("close-workbench").boundingBox())!;
  expect(shade.x + shade.width).toBe(900);
  expect(shade.y).toBeGreaterThan(tabs.y + tabs.height);
  await page.setViewportSize({ width: 1200, height: 760 });
  await expect(veil).toHaveCSS("opacity", "0");
});

test("settings headers end on the line of the arrows below them", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-agents").click();
  const arrow = page.getByTestId("provider-add").locator("img").last();
  const box = (await arrow.boundingBox())!;
  expect(await centre(page, "providers-check-all")).toBe(box.x + box.width / 2);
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
