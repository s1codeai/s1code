import { expect, test, type Locator, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { scenarioTest } from "./scenarios";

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

const ring = (control: Locator) => control.evaluate((node) => getComputedStyle(node).boxShadow);

async function sendImages(page: Page, names: string[]) {
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("No attachments or file mentions.");
  const input = page.getByTestId("composer-input");
  await input.click();
  await input.locator("textarea").evaluate((field, files) => {
    const bytes = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="), (char) => char.charCodeAt(0));
    const data = new DataTransfer();
    for (const name of files) data.items.add(new File([bytes], name, { type: "image/png" }));
    field.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  }, names);
  for (const name of names) await expect(input).toContainText(name);
  await page.getByTestId("send").click();
  for (const name of names) await expect(chat).toContainText(`${name} (image/png`);
  return page.getByRole("button", { name: `Preview ${names[0]}` });
}

scenarioTest("images opened with the pointer page and close without a focus ring", async ({ page, startChat }) => {
  await startChat("attach", "Show images without a ring");
  const thumb = await sendImages(page, ["one.png", "two.png", "three.png"]);
  const close = page.getByTestId("dialog-close");
  const count = page.getByTestId("result-page");

  await thumb.click();
  await expect(count).toHaveText("1 / 3");
  await page.keyboard.press("ArrowRight");
  await expect(count).toHaveText("2 / 3");
  await expect(close).not.toBeFocused();
  expect(await ring(close)).toBe("none");

  const next = page.getByTestId("result-next");
  await next.click();
  await expect(count).toHaveText("3 / 3");
  await page.keyboard.press("ArrowLeft");
  await expect(count).toHaveText("2 / 3");
  expect(await ring(next)).toBe("none");

  await page.keyboard.press("Escape");
  await expect(close).toHaveCount(0);
  await expect(thumb).not.toBeFocused();
  expect(await ring(thumb)).toBe("none");
});

scenarioTest("images opened with the keyboard keep the focus in view and give it back", async ({ page, startChat }) => {
  await startChat("attach", "Show images from the keyboard");
  const thumb = await sendImages(page, ["one.png", "two.png"]);
  await thumb.press("Enter");
  const close = page.getByTestId("dialog-close");
  await expect(close).toBeFocused();
  await expect.poll(() => ring(close)).toContain("inset");
  await page.keyboard.press("Escape");
  await expect(thumb).toBeFocused();
});

test("closing summoned tools with Escape leaves the focus in the composer", async ({ page }) => {
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await expect(page.getByTestId("close-workbench")).toBeVisible();
  const summon = page.getByTestId("toggle-details");
  const field = page.getByTestId("composer-input").locator("textarea");
  await field.focus();
  await page.keyboard.press("ControlOrMeta+Shift+b");
  await expect(page.getByTestId("details-card")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("details-card")).toHaveCount(0);
  await expect(field).toBeFocused();
  expect(await ring(summon)).toBe("none");

  await summon.click();
  await page.getByTestId("details-context").press("Enter");
  await expect(page.getByTestId("context-summary")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("context-summary")).toHaveCount(0);
  await expect(page.getByTestId("details-context")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(summon).toBeFocused();
});
