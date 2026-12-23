import { expect } from "@playwright/test";
import { scenarioTest as test } from "./scenarios";

test("a sent message shows its actions on hover, on the text's right edge", async ({ page, startChat }) => {
  await startChat("steer", "Line up the actions");
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("Send a follow-up prompt");
  await expect(chat.getByText("queued", { exact: true })).toHaveCount(0);
  const bubble = chat.getByTestId(/^bubble-itm_/).first();
  const actions = chat.getByTestId(/^bubble-actions-/).first();
  await page.mouse.move(4, 4);
  await expect(actions).toHaveCSS("opacity", "0");
  await bubble.hover();
  await expect(actions).toHaveCSS("opacity", "1");
  const box = (await bubble.boundingBox())!;
  const edit = (await chat.getByTestId(/^bubble-edit-/).first().boundingBox())!;
  expect(edit.y).toBeGreaterThanOrEqual(box.y + box.height);
  expect(edit.x + edit.width).toBe(box.x + box.width - 6);
  await page.getByTestId("stop").click();
  await expect(page.getByTestId("stop")).toBeHidden();
});

test.describe("with motion", () => {
  test.use({ contextOptions: { reducedMotion: "no-preference" }, reducedMotion: "no-preference" });

  test("editing grows out of the bubble and folds back into it", async ({ page, startChat }) => {
    await startChat("steer", "Reword this request");
    const chat = page.getByTestId("conversation");
    await expect(chat).toContainText("Send a follow-up prompt");
    const bubble = chat.getByTestId(/^bubble-itm_/).first();
    const before = (await bubble.boundingBox())!;
    const composer = page.getByTestId("edit-composer");
    for (const leave of ["edit-cancel", "Escape"]) {
      await bubble.hover();
      await chat.getByTestId(/^bubble-edit-/).first().click();
      await expect(composer.locator("textarea")).toBeFocused();
      await expect(bubble).toHaveCount(0);
      await expect.poll(() => composer.evaluate((node) => {
        const own = [node, node.parentElement!, node.parentElement!.parentElement!];
        return own.map((part) => getComputedStyle(part).clipPath);
      })).toEqual(["none", "none", "none"]);
      const open = (await composer.boundingBox())!;
      expect(open.x + open.width).toBe(before.x + before.width);
      expect(open.y).toBe(before.y);
      if (leave === "Escape") await page.keyboard.press("Escape");
      else await page.getByTestId(leave).click();
      await expect(composer).toHaveCount(0);
      expect(await bubble.boundingBox()).toEqual(before);
    }
    await page.getByTestId("stop").click();
    await expect(page.getByTestId("stop")).toBeHidden();
  });
});
