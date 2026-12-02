import { expect, test, type Locator } from "@playwright/test";

async function horizontalBounds(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error(`Missing bounds for ${element}`);
  return { left: box.x, center: box.x + box.width / 2, right: box.x + box.width };
}

for (const width of [1180, 420]) {
  test(`the transcript and composer share their column width and inner axes at ${width}px`, async ({ page }) => {
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Fix the workspace sidebar hover and context menu", exact: true }).click();
    await page.setViewportSize({ width, height: 980 });
    const transcript = page.getByTestId("conversation");
    await transcript.getByTestId("worked").first().click();
    const editor = page.getByTestId("composer-input");
    const placeholder = await horizontalBounds(editor.getByText("Send a follow-up", { exact: false }).filter({ visible: true }).last());
    const draft = "Check the reading axes";
    await editor.locator("textarea").fill(draft);
    const typed = editor.getByText(draft, { exact: true }).filter({ visible: true });
    await expect(typed).toBeVisible();
    const prose = await horizontalBounds(transcript.getByText(/^The context menu owns/).first());
    const files = await horizontalBounds(transcript.getByTestId("file-list").first());
    const composer = await horizontalBounds(page.getByTestId("composer-bar"));
    const task = await horizontalBounds(transcript.getByText("Verify sidebar interactions", { exact: true }).first());
    const user = await horizontalBounds(transcript.getByTestId(/^bubble-itm_/).first());
    const env = page.getByTestId("env-menu");
    const plus = await horizontalBounds(page.getByTestId("plus-menu").first().locator("img").first());
    const envIcon = await horizontalBounds(env.locator("img").first());
    const send = await horizontalBounds(page.getByTestId("send"));
    const ring = await horizontalBounds(page.getByTestId("context-ring").locator("canvas"));
    expect(composer.left).toBe(files.left - 13);
    expect(composer.right).toBe(files.right + 13);
    expect(composer.left).toBe(prose.left - 13);
    expect(composer.right).toBe(user.right + 13);
    expect(envIcon.center).toBe(plus.center);
    expect(ring.center).toBe(send.center);
    expect(task.left).toBe(prose.left + 32);
    expect((await horizontalBounds(typed)).left).toBe(placeholder.left);
    expect((await horizontalBounds(env.getByText("repo", { exact: true }))).left).toBe(envIcon.right + 4);
    await page.setViewportSize({ width, height: 480 });
    await expect.poll(() => transcript.evaluate((el) => el.scrollHeight - el.clientHeight)).toBeGreaterThan(80);
    await transcript.evaluate((el) => {
      el.scrollTop = Math.floor((el.scrollHeight - el.clientHeight) / 2);
    });
    const topFade = page.getByTestId("fade-top");
    const bottomFade = page.getByTestId("fade-bottom");
    await expect(topFade).toHaveCSS("opacity", "1");
    await expect(bottomFade).toHaveCSS("opacity", "1");
    const topBox = await topFade.boundingBox();
    const bottomBox = await bottomFade.boundingBox();
    expect(topBox?.height).toBe(48);
    expect(bottomBox?.height).toBe(48);
  });
}
