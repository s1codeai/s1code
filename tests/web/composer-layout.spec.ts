import { expect, test, type Locator } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { archiveThread, openSegments, startScenario, topmostWorked } from "./scenarios";

async function horizontalBounds(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error(`Missing bounds for ${element}`);
  return { left: box.x, center: box.x + box.width / 2, right: box.x + box.width };
}

test("the reading inset and composer overhang stay aligned across the wide breakpoint", async ({ page }) => {
  await openSeededThread(page);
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

test("the navigation preview aligns with the hovered message tick", async ({ page }) => {
  const title = "Open a thread for message navigation";
  await startScenario(page, "tools", title);
  try {
    const transcript = page.getByTestId("conversation");
    await expect(transcript.getByTestId("worked")).toBeVisible();
    const prompt = "Check message navigation";
    await page.getByTestId("composer-input").locator("textarea").fill(prompt);
    await page.getByTestId("send").click();
    await expect(transcript.getByTestId("worked")).toHaveCount(2);
    await expect(transcript.getByTestId("working")).toHaveCount(0);
    const tick = page.getByTestId("nav-rail").getByRole("button", { name: `Jump to “${prompt}”` });
    const marker = await tick.getAttribute("data-testid");
    await tick.hover();
    const bounds = await page.waitForFunction(({ marker, prompt }) => {
      const bar = document.querySelector(`[data-testid="${marker}"]`);
      const preview = document.querySelector('[data-testid="nav-preview"]');
      if (!bar || !preview?.textContent?.includes(prompt) || !preview.checkVisibility({ opacityProperty: true })) return null;
      const box = preview.getBoundingClientRect();
      return { y: box.y, height: box.height, top: bar.getBoundingClientRect().y };
    }, { marker, prompt }, { timeout: 5000 });
    const box = await bounds.jsonValue();
    if (!box) throw new Error("Missing navigation preview bounds");
    const bottom = page.viewportSize()!.height - 8;
    expect(Math.round(box.y)).toBe(Math.round(Math.min(bottom - box.height, Math.max(8, box.top))));
  } finally {
    await page.mouse.move(4, 4);
    await archiveThread(page, title);
  }
});

for (const width of [1180, 420]) {
  test(`the transcript and composer share their column width and inner axes at ${width}px`, async ({ page }) => {
    const warnings: string[] = [];
    page.on("console", (message) => {
      if (message.text().includes("IndexSizeError")) warnings.push(message.text());
    });
    await openSeededThread(page);
    await page.setViewportSize({ width, height: 980 });
    const transcript = page.getByTestId("conversation");
    await expect(page.getByTestId(width < 600 ? "open-drawer" : "sidebar")).toBeVisible();
    const worked = await topmostWorked(transcript);
    await worked.click();
    await openSegments(transcript);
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
    const permission = await horizontalBounds(page.getByTestId("permission-menu"));
    expect(composer.left).toBe(prose.left - 13);
    expect(composer.right).toBe(user.right + 13);
    expect(permission.right).toBe(send.right);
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
    const stackedPermission = await horizontalBounds(page.getByTestId("permission-menu"));
    const edBox = await editor.boundingBox();
    const sendBox = await page.getByTestId("send").boundingBox();
    expect(stackedEditor.left).toBeGreaterThanOrEqual(bar.left);
    expect(stackedEditor.right).toBeLessThanOrEqual(bar.right - 4);
    expect(stackedEditor.right - stackedEditor.left).toBeGreaterThan((bar.right - bar.left) - 12);
    expect((edBox?.y ?? 0) + (edBox?.height ?? 0)).toBeLessThanOrEqual(sendBox?.y ?? 0);
    expect(stackedPermission.right).toBe(stackedSend.right);
    expect(warnings).toEqual([]);
  });
}

test("composer suggestions overlay the transcript and find workspace files before the first message", async ({ page }) => {
  await openSeededThread(page);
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
  await expect(editor.getByTestId("mention-chip-[modify.txt](./fixture/modify.txt)")).toHaveText("modify.txt");
  await expect(page.getByTestId("mention-list")).toHaveCount(0);
});

test("a pasted image stays mounted while typing and can be deleted at the caret", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await page.keyboard.insertText("left right");
  await page.keyboard.press("Home");
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowRight");
  await editor.locator("textarea").evaluate((input) => {
    const data = new DataTransfer();
    const png = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII="), c => c.charCodeAt(0));
    data.items.add(new File([png], "shot.png", { type: "image/png" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  });
  const strip = page.getByTestId("composer-bar-attachments");
  const image = strip.getByRole("img", { name: "shot.png" });
  await expect(image).toBeVisible();
  const inline = editor.getByTestId(/^inline-attachment-/);
  await expect(inline.getByRole("img", { name: "shot.png" })).toBeVisible();
  const initial = await image.elementHandle();
  const initialInline = await inline.getByRole("img", { name: "shot.png" }).elementHandle();
  await page.keyboard.insertText("more ");
  await expect(editor).toContainText("more ");
  expect(await initial.evaluate(node => node.isConnected)).toBe(true);
  expect(await initialInline.evaluate(node => node.isConnected)).toBe(true);
  const checkPosition = async () => {
    await expect(inline).toHaveText("shot.png");
    const chip = await horizontalBounds(inline);
    expect(chip.left).toBeGreaterThanOrEqual((await horizontalBounds(editor.getByText("left", { exact: true }))).right);
    expect(chip.right).toBeLessThanOrEqual((await horizontalBounds(editor.getByText("more right", { exact: true }))).left);
  };
  await checkPosition();
  await page.reload();
  await expect(image).toBeVisible();
  await checkPosition();
  await editor.click();
  await page.keyboard.press("Home");
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Delete");
  await expect(strip).toHaveCount(0);
  await expect(editor).toContainText("left more right");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(image).toBeVisible();
  await checkPosition();
  await strip.getByRole("button", { name: "Remove shot.png" }).click();
  await expect(inline).toHaveCount(0);
});

test("composer renders Markdown and reveals only the syntax being edited", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await page.keyboard.insertText("**bold** and `code`");
  const delimiters = editor.locator("span").filter({ hasText: /^\*\*$/ });
  await expect(delimiters.first()).toHaveCSS("font-size", "0px");
  await expect(editor.getByText("bold", { exact: true })).toHaveCSS("font-weight", "600");
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowRight");
  await expect(delimiters.first()).toHaveCSS("font-size", "15px");
  await expect(editor.locator("span").filter({ hasText: /^`$/ }).first()).toHaveCSS("font-size", "0px");
});

test("a file attachment uses its name inline, survives typing and is removed with its chip", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await page.keyboard.insertText("Read ");
  await editor.locator("textarea").evaluate((input) => {
    const data = new DataTransfer();
    data.items.add(new File(["project notes"], "notes.md", { type: "text/markdown" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  });
  const strip = page.getByTestId("composer-bar-attachments");
  await expect(strip).toContainText("notes.md");
  await expect(editor.getByTestId(/^inline-attachment-/)).toHaveText("notes.md");
  await page.keyboard.insertText("!");
  await expect(editor).toContainText("!");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Backspace");
  await expect(strip).toHaveCount(0);
  await expect(editor).not.toContainText("notes.md");
});
