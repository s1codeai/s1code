import { expect, test } from "@playwright/test";
import { openSeededThread } from "./checkout";

test("the sidebar divider takes the keyboard, shows its focus and keeps the width it moves to", async ({ page }) => {
  await openSeededThread(page);
  const sidebar = page.getByTestId("sidebar");
  const divider = page.getByRole("slider", { name: "Resize sidebar" });
  const width = async () => Math.round((await sidebar.boundingBox())?.width ?? 0);
  const lit = () => divider.evaluate((node) => [...node.querySelectorAll("*")]
    .some((entry) => ["rgb(47, 111, 228)", "rgb(125, 166, 255)"].includes(getComputedStyle(entry).backgroundColor)));
  const start = await width();
  await expect.poll(() => lit()).toBe(false);
  await page.getByTestId("agent-menu").focus();
  await page.keyboard.press("Tab");
  await expect(divider).toBeFocused();
  await expect.poll(lit).toBe(true);
  await page.keyboard.press("ArrowRight");
  await expect.poll(width).toBe(start + 10);
  await page.reload();
  await expect(sidebar).toBeVisible();
  await expect.poll(width).toBe(start + 10);
  for (let step = 0; step < 6; step += 1) {
    await divider.focus();
    await page.keyboard.press("ArrowLeft");
  }
  await expect.poll(width).toBe(240);
});
