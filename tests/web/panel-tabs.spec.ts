import { expect, test, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";

const tabs = (page: Page) => page.getByTestId("workbench-tabs").getByTestId(/^tab-(?!.*-close$)/);
const names = (page: Page) => tabs(page).evaluateAll((all) =>
  all.toSorted((a, b) => a.getBoundingClientRect().x - b.getBoundingClientRect().x).map((tab) => tab.getAttribute("aria-label")));

async function add(page: Page, kind: string, count: number) {
  await page.getByTestId("workbench-add-trigger").click();
  await page.getByTestId(`add-${kind}`).click();
  await expect(tabs(page)).toHaveCount(count);
}

test("workbench tabs shrink together, then scroll beside a fixed add button, and move by mouse or keyboard", async ({ page }) => {
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-changes").click();
  await add(page, "files", 2);
  await add(page, "history", 3);
  const selected = page.getByTestId("tab-history");
  const fill = () => selected.evaluate((tab) => getComputedStyle(tab).backgroundColor);
  await page.getByTestId("tab-files").hover();
  await expect(page.getByTestId("tab-files-close")).toBeVisible();
  const resting = await fill();
  await selected.hover();
  await expect(page.getByTestId("tab-history-close")).toBeVisible();
  await expect.poll(() => fill()).toBe(resting);
  const [diff, files, history] = await names(page);
  const first = await tabs(page).first().boundingBox();
  const last = await page.getByTestId("tab-history").boundingBox();
  if (!first || !last) throw new Error("the tabs are not laid out");
  expect(last.width).toBeCloseTo(first.width, 0);

  await page.mouse.move(last.x + 30, last.y + 14);
  await page.mouse.down();
  await page.mouse.move(first.x + 20, last.y + 14, { steps: 8 });
  await page.mouse.up();
  await expect.poll(() => names(page)).toEqual([history, diff, files]);

  await page.getByTestId("tab-history").focus();
  await page.keyboard.press("Shift+ArrowRight");
  await expect.poll(() => names(page)).toEqual([diff, history, files]);

  for (const count of [4, 5, 6]) await add(page, "terminal", count);
  const strip = await page.getByTestId("workbench-tabs").boundingBox();
  const newest = await tabs(page).nth(3).boundingBox();
  const plus = await page.getByTestId("workbench-add-trigger").boundingBox();
  if (!strip || !newest || !plus) throw new Error("the strip is not laid out");
  expect(newest.width).toBe(100);
  expect(6 * newest.width).toBeGreaterThan(strip.width);
  expect(plus.x).toBeGreaterThanOrEqual(strip.x + strip.width);

  const offset = () => page.getByTestId("workbench-tabs").evaluate((node) => Math.round(node.scrollLeft));
  const end = await offset();
  expect(end).toBeGreaterThan(60);
  await page.getByTestId("workbench-tabs").hover();
  await page.mouse.wheel(0, -20);
  await expect.poll(offset).toBe(end - 20);
  await page.mouse.wheel(-40, 6);
  await expect.poll(offset).toBe(end - 60);
  await page.mouse.wheel(30, 0);
  await expect.poll(offset).toBe(end - 30);
});
