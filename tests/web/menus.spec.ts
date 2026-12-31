import { expect, test, type Locator, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";

type MenuFrame = { lit: number; place: string };

const middle = async (row: Locator) => {
  const box = await row.boundingBox();
  if (!box) throw new Error("the row is not on screen");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};

async function everyFrame(page: Page, run: () => Promise<void>): Promise<MenuFrame[][]> {
  await page.evaluate(() => {
    const frames: { lit: number; place: string }[][] = [];
    const sample = () => {
      frames.push([...document.querySelectorAll('[role="menu"]')].map((menu) => {
        const { x, y, width, height } = menu.getBoundingClientRect();
        return { lit: menu.querySelectorAll('[data-testid$="-lit"]').length, place: [x, y, width, height].map(Math.round).join() };
      }));
      handle = requestAnimationFrame(sample);
    };
    let handle = requestAnimationFrame(sample);
    Object.assign(window, {
      menuFrames: () => {
        cancelAnimationFrame(handle);
        return frames;
      },
    });
  });
  await run();
  return page.evaluate(() => (window as unknown as { menuFrames: () => { lit: number; place: string }[][] }).menuFrames());
}

test("an open menu keeps its place and lights one row in every frame", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("sidebar-options").click();
  await id("sidebar-status").hover();
  await expect(id("sidebar-status-draft")).toBeVisible();
  await expect(id("sidebar-status-lit")).toBeVisible();
  const frames = await everyFrame(page, async () => {
    await id("sidebar-status-draft").click();
    await expect(id("sidebar-status")).toHaveAccessibleName(/6 of 7$/);
    await id("sidebar-status-draft").click();
    await expect(id("sidebar-status")).toHaveAccessibleName(/All$/);
    for (const row of ["sidebar-mark-read", "sidebar-auto-done", "sidebar-ordering", "sidebar-grouping"]) {
      const { x, y } = await middle(id(row));
      await page.mouse.move(x, y, { steps: 8 });
      await expect(id(`${row}-lit`)).toBeVisible();
    }
  });
  const root = frames.map(([menu]) => menu);
  expect([...new Set(root.map((menu) => menu?.place))]).toHaveLength(1);
  expect([...new Set(root.map((menu) => menu?.lit))]).toEqual([1]);
  expect(frames.flat().filter((menu) => menu.lit > 1)).toEqual([]);
});

test("the pointer may cross a row on its way into a submenu, and resting there switches to it", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("sidebar-options").click();
  await id("sidebar-auto-done").hover();
  const target = id("sidebar-auto-days-30");
  await expect(target).toBeVisible();
  const [from, crossed, to] = [await middle(id("sidebar-auto-done")), await middle(id("sidebar-mark-read")), await middle(target)];
  const x = from.x + (to.x - from.x) * (crossed.y - from.y) / (to.y - from.y);
  await page.mouse.move(x, crossed.y);
  await page.mouse.move(to.x, to.y);
  await expect(id("sidebar-auto-days-30-lit")).toBeVisible();
  await expect(id("sidebar-auto-done-lit")).toBeVisible();

  await id("sidebar-auto-done").hover();
  await page.mouse.move(x, crossed.y);
  await expect(id("sidebar-mark-read-lit")).toBeVisible();
  await expect(target).toHaveCount(0);
});
