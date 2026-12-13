import { expect, test, type Locator } from "@playwright/test";
import { archiveThread, startScenario } from "./scenarios";

async function horizontalBounds(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error(`Missing bounds for ${element}`);
  return { left: box.x, center: box.x + box.width / 2, right: box.x + box.width };
}

test("the reading inset and composer overhang stay aligned across the wide breakpoint", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name: "Fix the workspace sidebar hover and context menu", exact: true }).click();
  const main = page.getByTestId("main");
  const composer = page.getByTestId("composer-bar");
  const conversation = page.getByTestId("conversation");
  const bubble = conversation.getByTestId(/^bubble-itm_/).first();
  await expect(bubble).toBeVisible();
  const insets: number[] = [];
  for (const width of [899, 900, 901]) {
    await page.setViewportSize({ width, height: 980 });
    const sidebarWidth = width < 900 ? 240 : 260;
    await expect(page.getByTestId("sidebar")).toHaveCSS("width", `${sidebarWidth}px`);
    await expect(main).toHaveCSS("width", `${width - sidebarWidth - 1}px`);
    const user = await horizontalBounds(bubble);
    expect((await horizontalBounds(conversation)).right - user.right).toBe(32);
    expect((await horizontalBounds(composer)).right - user.right).toBe(13);
    insets.push((await horizontalBounds(main)).right - user.right);
  }
  expect(new Set(insets).size).toBe(1);
});

test("the usage card stays open in the hover gap and can be pinned", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name: "Fix the workspace sidebar hover and context menu", exact: true }).click();
  const ring = page.getByTestId("context-ring");
  const usage = page.getByTestId("usage-tip");
  await ring.hover();
  await expect(usage).toBeVisible();
  const trigger = await ring.boundingBox();
  const card = await usage.boundingBox();
  if (!trigger || !card) throw new Error("Missing usage card bounds");
  const x = trigger.x + trigger.width / 2;
  const gap = (trigger.y + card.y + card.height) / 2;
  expect(card.y + card.height).toBeLessThan(trigger.y);
  await page.clock.install();
  await page.mouse.move(x, gap);
  await page.clock.runFor(300);
  await expect(usage).toBeVisible();
  await page.getByTestId("usage-card-context").hover();
  await expect(usage).toBeVisible();
  await page.mouse.move(4, 4);
  await expect(usage).toBeHidden();
  await ring.click();
  await expect(usage).toBeVisible();
  await page.mouse.move(4, 4);
  await expect(usage).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(usage).toBeHidden();
});

test("the navigation preview aligns with the hovered message tick", async ({ page }) => {
  await startScenario(page, "tools", "Open a thread for message navigation");
  await expect(page.getByTestId("worked")).toBeVisible();
  const prompt = "Check message navigation";
  await page.getByTestId("composer-input").locator("textarea").fill(prompt);
  await page.getByTestId("send").click();
  await expect(page.getByTestId("conversation").getByTestId("worked")).toHaveCount(2);
  const tick = page.getByTestId("nav-rail").getByRole("button", { name: `Jump to “${prompt}”` });
  await tick.hover();
  const preview = page.getByTestId("nav-preview").filter({ hasText: prompt });
  await expect(preview).toBeVisible();
  const [box, bar] = await Promise.all([preview.boundingBox(), tick.boundingBox()]);
  if (!box || !bar) throw new Error("Missing navigation preview bounds");
  const bottom = page.viewportSize()!.height - 8;
  expect(Math.round(box.y)).toBe(Math.round(Math.min(bottom - box.height, Math.max(8, bar.y))));
  await page.mouse.move(4, 4);
  await archiveThread(page, "Open a thread for message navigation");
});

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
