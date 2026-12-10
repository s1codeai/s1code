import { expect, test, type Locator } from "@playwright/test";

async function horizontalBounds(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error(`Missing bounds for ${element}`);
  return { left: box.x, center: box.x + box.width / 2, right: box.x + box.width };
}

for (const width of [1180, 420]) {
  test(`the transcript and composer share their column width and inner axes at ${width}px`, async ({ page }) => {
    const warnings: string[] = [];
    page.on("console", (message) => {
      if (message.text().includes("IndexSizeError")) warnings.push(message.text());
    });
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Fix the workspace sidebar hover and context menu", exact: true }).click();
    await page.setViewportSize({ width, height: 980 });
    const transcript = page.getByTestId("conversation");
    await transcript.getByTestId("worked").first().click();
    const folded = transcript.locator('[data-testid="trace-segment"][aria-expanded="false"]').filter({ visible: true });
    await expect(folded.first()).toBeVisible();
    for (let left = await folded.count(); left > 0; left = await folded.count()) await folded.first().click();
    const editor = page.getByTestId("composer-input");
    const placeholder = await horizontalBounds(editor.getByText("Send a follow-up", { exact: false }).filter({ visible: true }).last());
    const draft = "Check the reading axes";
    await editor.locator("textarea").fill(draft);
    const typed = editor.getByText(draft, { exact: true }).filter({ visible: true });
    await expect(typed).toBeVisible();
    const prose = await horizontalBounds(transcript.getByText(/^The context menu owns/).first());
    const composer = await horizontalBounds(page.getByTestId("composer-bar"));
    const task = await horizontalBounds(transcript.getByText("Verify sidebar interactions", { exact: true }).first());
    const user = await horizontalBounds(transcript.getByTestId(/^bubble-itm_/).first());
    const send = await horizontalBounds(page.getByTestId("send"));
    const ring = await horizontalBounds(page.getByTestId("context-ring").locator("canvas"));
    expect(composer.left).toBe(prose.left - 13);
    expect(composer.right).toBe(user.right + 13);
    expect(ring.center).toBe(send.center);
    expect(task.left).toBe(prose.left + 32);
    expect((await horizontalBounds(typed)).left).toBe(placeholder.left);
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
    const step = await transcript.getByTestId(/^step-itm_/).first().boundingBox();
    expect(step?.height).toBeLessThan(30);

    await page.setViewportSize({ width, height: 720 });
    await editor.click();
    await page.keyboard.press("Shift+Enter");
    await page.keyboard.insertText("Second line to expand the composer into a full-width box.");
    const bar = await horizontalBounds(page.getByTestId("composer-bar"));
    const stackedEditor = await horizontalBounds(editor);
    const stackedSend = await horizontalBounds(page.getByTestId("send"));
    const stackedRing = await horizontalBounds(page.getByTestId("context-ring").locator("canvas"));
    const edBox = await editor.boundingBox();
    const sendBox = await page.getByTestId("send").boundingBox();
    expect(stackedEditor.left).toBeGreaterThanOrEqual(bar.left);
    expect(stackedEditor.right).toBeLessThanOrEqual(bar.right - 4);
    expect(stackedEditor.right - stackedEditor.left).toBeGreaterThan((bar.right - bar.left) - 12);
    expect((edBox?.y ?? 0) + (edBox?.height ?? 0)).toBeLessThanOrEqual(sendBox?.y ?? 0);
    expect(stackedRing.center).toBe(stackedSend.center);
    expect(warnings).toEqual([]);
  });
}

test("composer suggestions overlay the transcript and find workspace files before the first message", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name: "Fix the workspace sidebar hover and context menu", exact: true }).click();
  const transcript = page.getByTestId("conversation");
  await expect(transcript).toBeVisible();
  const bounds = await transcript.boundingBox();
  await page.getByTestId("composer-input").click();
  await page.keyboard.insertText("/");
  await expect(page.getByTestId("mention-command-side")).toBeVisible();
  expect(await transcript.boundingBox()).toEqual(bounds);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("mention-list")).toHaveCount(0);
  await page.getByTestId("nav-new").click();
  await page.setViewportSize({ width: 420, height: 720 });
  const editor = page.getByTestId("new-input");
  await editor.click();
  await page.keyboard.insertText("@modify");
  await expect(page.getByTestId("mention-fixture/modify.txt")).toBeVisible();
  await page.keyboard.press("Tab");
  await expect(editor).toContainText("[modify.txt](./fixture/modify.txt)");
  await expect(page.getByTestId("mention-list")).toHaveCount(0);
});
