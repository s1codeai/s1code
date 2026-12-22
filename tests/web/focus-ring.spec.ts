import { expect, test, type Page } from "@playwright/test";

const FOCUS = ["47, 111, 228", "125, 166, 255"];

async function unmarkedStops(page: Page) {
  const seen = new Set<string>();
  const missing: string[] = [];
  for (let step = 0; step < 80; step += 1) {
    await page.keyboard.press("Shift+Tab");
    const stop = await page.evaluate(async (focus) => {
      await new Promise((settled) => requestAnimationFrame(() => requestAnimationFrame(settled)));
      const element = document.activeElement as HTMLElement | null;
      if (!element || element === document.body) return null;
      const name = element.dataset.testid || element.getAttribute("aria-label") || element.tagName;
      const lit = (node: Element) => {
        const style = getComputedStyle(node);
        return focus.some((color) => style.boxShadow.includes(color));
      };
      if (element.matches("input, textarea")) return { name, shown: true };
      if (element.getAttribute("role") === "slider") {
        return { name, shown: [...element.querySelectorAll("*")].some((node) => focus.some((color) => getComputedStyle(node).backgroundColor === `rgb(${color})`)) };
      }
      let node: Element | null = element;
      for (let depth = 0; node && depth < 4; depth += 1, node = node.parentElement) {
        if (lit(node)) return { name, shown: true };
      }
      return { name, shown: false };
    }, FOCUS);
    if (!stop) continue;
    if (seen.has(stop.name)) break;
    seen.add(stop.name);
    if (!stop.shown) missing.push(stop.name);
  }
  expect(seen.size).toBeGreaterThan(3);
  return missing;
}

test("every Tab stop on the main, new chat and settings pages shows its focus", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("sidebar")).toBeVisible({ timeout: 20000 });
  expect(await unmarkedStops(page)).toEqual([]);

  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("new-agent-menu")).toBeVisible();
  expect(await unmarkedStops(page)).toEqual([]);

  await page.getByTestId("nav-settings").click();
  await expect(page.getByTestId("settings-back")).toBeVisible();
  expect(await unmarkedStops(page)).toEqual([]);
});

test("a focused text field shows a neutral border and no coloured frame", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  const input = page.getByTestId("settings-search");
  await input.click();
  await expect(input.getByRole("textbox")).toBeFocused();
  const frames = await input.getByRole("textbox").evaluate((node) => {
    const seen: string[] = [];
    for (let at: Element | null = node, depth = 0; at && depth < 4; at = at.parentElement, depth += 1) {
      const { boxShadow, borderTopColor, outlineStyle, outlineColor } = getComputedStyle(at);
      seen.push(boxShadow, borderTopColor, outlineStyle === "none" ? "none" : outlineColor);
    }
    return seen;
  });
  for (const color of FOCUS) expect(frames.filter((frame) => frame.includes(color))).toEqual([]);
});

test("a pressed control shows no focus ring and the keyboard brings it back", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  const trigger = page.getByTestId("new-agent-menu");
  await expect(trigger).toBeVisible();
  await trigger.click();
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  await expect.poll(() => trigger.evaluate((node) => getComputedStyle(node).boxShadow)).toContain("inset");
  await page.getByTestId("new-worktree-toggle").click();
  await expect.poll(() => page.getByTestId("new-worktree-toggle").evaluate((node) => getComputedStyle(node).boxShadow)).toBe("none");
});

test("Tab types a tab in the composer and Shift+Tab still leaves it", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  const editor = page.getByTestId("new-input");
  await editor.click();
  await page.keyboard.insertText("a");
  await page.keyboard.press("Tab");
  await page.keyboard.insertText("b");
  await expect.poll(() => editor.evaluate((node) => node.textContent ?? "")).toContain("a\tb");
  await page.keyboard.press("Shift+Tab");
  await expect(editor.locator("textarea")).not.toBeFocused();
});
