import { expect, test, type Locator, type Page } from "@playwright/test";
import { openSeededThread, seededThread } from "./checkout";
import { markDone, openSegments, pickScenario, say, startScenario, topmostWorked } from "./scenarios";

async function horizontalBounds(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error(`Missing bounds for ${element}`);
  return { left: box.x, center: box.x + box.width / 2, right: box.x + box.width };
}

async function middle(element: Locator) {
  return element.evaluate(node => {
    const { y, height } = node.getBoundingClientRect();
    return y + height / 2;
  });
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
    await expect.poll(async () => (await horizontalBounds(conversation)).right).toBe((await horizontalBounds(main)).right);
    await expect.poll(async () => (await horizontalBounds(composer)).right - user.right).toBe(13);
    insets.push((await horizontalBounds(main)).right - user.right);
  }
  expect(new Set(insets).size).toBe(1);
});

test("the message rail waits for a long chat, stays at the page centre, previews messages and tucks away in a narrow pane", async ({ page }) => {
  const title = "Open a thread for message navigation";
  const rail = page.getByTestId("nav-rail");
  const strip = page.getByTestId("nav-strip");
  const ticks = rail.getByTestId(/^nav-mark-/);
  await startScenario(page, "markdown", title);
  try {
    await expect(page.getByTestId("copy-answer").first()).toBeVisible();
    await expect(rail).toHaveCount(0);
    await say(page, "Check message navigation");
    await expect(rail).toHaveCount(0);
    await say(page, "Look at it once more");
    await expect(ticks).toHaveCount(3);
    await expect(rail).toHaveCSS("opacity", "1");
    await expect(strip).toHaveAccessibleName("Jump to “Look at it once more”");
    await expect.poll(() => middle(strip)).toBe(400);
    const place = await strip.boundingBox();
    const bar = page.getByTestId("composer-bar");
    const short = (await bar.boundingBox())!.height;
    await page.getByTestId("composer-input").click();
    for (let line = 1; line <= 8; line++) {
      await page.keyboard.insertText(`line ${line}`);
      await page.keyboard.press("Shift+Enter");
    }
    await expect.poll(async () => (await bar.boundingBox())!.height).toBeGreaterThan(short + 100);
    await expect.poll(() => strip.boundingBox()).toEqual(place);
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.press("Backspace");
    await expect.poll(async () => (await bar.boundingBox())!.height).toBe(short);
    await ticks.nth(1).hover({ force: true });
    const preview = page.getByTestId("nav-preview");
    await expect(preview).toContainText("Check message navigation");
    await expect(strip).toHaveAccessibleName("Jump to “Check message navigation”");
    const tick = (await ticks.nth(1).boundingBox())!;
    const card = (await preview.boundingBox())!;
    expect(Math.abs(card.y - tick.y)).toBeLessThanOrEqual(8);
    expect(card.x).toBeGreaterThan(tick.x + tick.width);
    await page.getByTestId("thread-title").hover();
    await expect(preview).toHaveCount(0);
    await page.setViewportSize({ width: 700, height: 800 });
    await expect(rail).toHaveCSS("opacity", "0");
    const edge = (await strip.boundingBox())!;
    await page.mouse.move(edge.x + 4, edge.y + edge.height / 2);
    await expect(rail).toHaveCSS("opacity", "1");
    await expect(preview).toBeVisible();
  } finally {
    await page.setViewportSize({ width: 1200, height: 800 });
    await page.mouse.move(4, 4);
    await markDone(page, title);
  }
});

test("the message rail marks the newest message on screen and keeps a chosen one until the reader scrolls", async ({ page }) => {
  const title = "Open a thread with two short messages";
  await startScenario(page, "markdown", title);
  try {
    await expect(page.getByTestId("copy-answer").first()).toBeVisible();
    await page.getByTestId("agent-menu").click();
    await pickScenario(page, "tools", "agent-menu");
    await say(page, "Ask a first short question");
    await say(page, "Then a second short question");
    const strip = page.getByTestId("nav-strip");
    const ticks = page.getByTestId("nav-rail").getByTestId(/^nav-mark-/);
    const bubble = (text: string) => page.getByTestId("conversation").getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true });
    await expect(ticks).toHaveCount(3);
    await expect(bubble("Ask a first short question")).toBeInViewport();
    await expect(bubble("Then a second short question")).toBeInViewport();
    await expect(strip).toHaveAccessibleName("Jump to “Then a second short question”");
    const older = (await ticks.nth(1).boundingBox())!;
    await page.mouse.click(older.x + 4, older.y + 1);
    await page.getByTestId("thread-title").hover();
    await expect(strip).toHaveAccessibleName("Jump to “Ask a first short question”");
    await expect(bubble("Then a second short question")).toBeInViewport();
    await page.getByTestId("conversation").hover();
    await page.mouse.wheel(0, 200);
    await expect(strip).toHaveAccessibleName("Jump to “Then a second short question”");
    await strip.focus();
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("Enter");
    await expect(strip).toHaveAccessibleName("Jump to “Ask a first short question”");
  } finally {
    await markDone(page, title);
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
    const model = await horizontalBounds(page.getByTestId("agent-menu"));
    expect(composer.left).toBe(prose.left - 13);
    expect(composer.right).toBe(user.right + 13);
    expect(placeholder.left - composer.left).toBe(44);
    expect(composer.right - send.right).toBe(8);
    expect(model.right).toBe(send.right);
    expect(task.left).toBe(prose.left + 24);
    await expect.poll(async () => (await horizontalBounds(typed)).left).toBe(placeholder.left);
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
    await page.keyboard.press("End");
    await page.keyboard.press("Shift+Enter");
    await page.keyboard.insertText("Second line to expand the composer into a full-width box.");
    await expect(editor).toContainText("Second line");
    const bar = await horizontalBounds(page.getByTestId("composer-bar"));
    const stackedEditor = await horizontalBounds(editor);
    const stackedSend = await horizontalBounds(page.getByTestId("send"));
    const stackedModel = await horizontalBounds(page.getByTestId("agent-menu"));
    const edBox = await editor.boundingBox();
    const sendBox = await page.getByTestId("send").boundingBox();
    await expect.poll(async () => (await horizontalBounds(typed)).left).toBe(prose.left);
    expect(stackedEditor.left).toBeGreaterThanOrEqual(bar.left);
    expect(stackedEditor.right).toBeLessThanOrEqual(bar.right);
    expect(stackedEditor.right - stackedEditor.left).toBeGreaterThan((bar.right - bar.left) - 12);
    expect((edBox?.y ?? 0) + (edBox?.height ?? 0)).toBeLessThanOrEqual(sendBox?.y ?? 0);
    expect(stackedModel.right).toBe(stackedSend.right);
    expect(warnings).toEqual([]);
  });
}

test("the focused draft survives a round trip through compact and narrow layouts", async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 800 });
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  const input = editor.locator("textarea");
  await editor.click();
  await page.keyboard.insertText("Keep my cursor");
  await expect(input).toBeFocused();
  await expect(editor).toContainText("Keep my cursor");
  const original = await input.elementHandle();
  for (const width of [780, 420, 1200]) {
    await page.setViewportSize({ width, height: 800 });
    await expect(page.getByTestId(width < 600 ? "open-drawer" : "sidebar")).toBeVisible();
    await expect(page.getByTestId("shell")).toHaveCSS("width", `${width}px`);
    await expect(editor).toContainText("Keep my cursor");
    await expect(input).toBeFocused();
    await expect.poll(() => original!.evaluate((node) => node.isConnected)).toBe(true);
    await page.keyboard.insertText(` ${width}`);
    await expect(editor).toContainText(String(width));
  }
  await expect(editor).toContainText("Keep my cursor 780 420 1200");
  await input.press("ControlOrMeta+a");
  await input.press("Backspace");
  await expect(editor).not.toContainText("Keep my cursor");
});

test("soft wrapping moves the draft above the buttons and releases it when space returns", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  const bar = page.getByTestId("composer-bar");
  const send = page.getByTestId("send");
  const draft = "Check the alignment of this draft as the conversation gets narrower.";
  await editor.click();
  await page.keyboard.insertText(draft);
  await expect(editor).toContainText(draft);
  await expect(bar).toHaveCSS("height", "44px");
  const button = await send.boundingBox();
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(page.getByTestId("open-drawer")).toBeVisible();
  await expect(editor).toHaveCSS("height", "48px");
  await expect.poll(async () => (await send.boundingBox())?.y).toBe(button?.y);
  await page.setViewportSize({ width: 1200, height: 800 });
  await expect(page.getByTestId("sidebar")).toBeVisible();
  await expect(editor).toHaveCSS("height", "24px");
  await expect(bar).toHaveCSS("height", "44px");
  await expect(editor.locator("textarea")).toBeFocused();
  await expect(editor).toContainText(draft);
});

test("a single-line draft leaves nothing to scroll whatever its Markdown", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  for (const draft of ["Plain 你好", "Mixed **bold** and `code`", "1. First item", "- Bullet", "# Heading"]) {
    await editor.locator("textarea").fill(draft);
    await expect(page.getByTestId("composer-bar")).toHaveCSS("height", "44px");
    await expect.poll(() => editor.evaluate((node) => [...node.querySelectorAll("*")]
      .filter((part) => part.tagName !== "TEXTAREA" && /auto|scroll/.test(getComputedStyle(part).overflowY))
      .map((part) => part.scrollHeight - part.clientHeight)), draft).toEqual([0]);
  }
});

test("a wide run and a narrow run with the same character count use their measured widths", async ({ page }) => {
  await openSeededThread(page);
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(page.getByTestId("open-drawer")).toBeVisible();
  const editor = page.getByTestId("composer-input");
  const bar = page.getByTestId("composer-bar");
  await editor.click();
  await page.keyboard.insertText("W".repeat(18));
  await expect(bar).toHaveCSS("height", "76px");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("i".repeat(18));
  await expect(bar).toHaveCSS("height", "44px");
});

test("composer suggestions overlay the transcript and find workspace files before the first message", async ({ page }) => {
  await openSeededThread(page);
  const transcript = page.getByTestId("conversation");
  await expect(transcript).toBeVisible();
  const bounds = await transcript.boundingBox();
  await page.getByTestId("composer-input").click();
  await page.keyboard.insertText("/");
  await expect(page.getByTestId("mention-command-side")).toBeVisible();
  await expect.poll(() => transcript.boundingBox()).toEqual(bounds);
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
  const inlineImage = inline.getByRole("img", { name: "shot.png", includeHidden: true });
  await expect(inlineImage).toBeVisible();
  const initial = await image.elementHandle();
  const initialInline = await inlineImage.elementHandle();
  await page.keyboard.insertText("more ");
  await expect(editor).toContainText("more ");
  await expect.poll(() => initial.evaluate(node => node.isConnected)).toBe(true);
  await expect.poll(() => initialInline.evaluate(node => node.isConnected)).toBe(true);
  const checkPosition = async () => {
    await expect(inline).toHaveText("shot.png");
    const chip = await horizontalBounds(inline);
    await expect.poll(async () => Math.abs(await middle(inline) - await middle(editor.getByText("left", { exact: true })))).toBeLessThanOrEqual(0.6);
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

test("inline models and Markdown keep the same single-line baseline", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  const frame = page.getByTestId("composer-bar");
  const send = page.getByTestId("send");
  const position = (element: Locator) => element.evaluate(node => {
    const { y, height } = node.getBoundingClientRect();
    return { y, height };
  });
  const layout = async () => Promise.all([frame, editor, send].map(position));
  await editor.click();
  await page.keyboard.insertText("Keep ");
  await expect(editor).toContainText("Keep");
  const initial = await layout();
  const prefix = editor.locator("span").filter({ hasText: /^Keep\s*$/ }).first();
  const baseline = await position(prefix);
  await page.keyboard.insertText("@tools-rich");
  await page.getByTestId("mention-model:fake/tools-rich").click();
  const model = page.getByTestId("mention-chip-model:fake/tools-rich");
  await expect(model).toBeVisible();
  await expect.poll(() => layout()).toEqual(initial);
  await expect.poll(async () => (await position(prefix)).y).toBe(baseline.y);
  await expect.poll(async () => (await position(model)).height).toBeLessThan(baseline.height);
  const center = await middle(editor);
  const add = page.getByTestId("plus-menu");
  for (const item of [model, model.getByTestId("reference-icon-model"), model.locator("span"), prefix, add, send, frame]) {
    await expect.poll(async () => Math.abs(await middle(item) - center), String(item)).toBeLessThanOrEqual(0.6);
  }
  await page.keyboard.insertText(" **bold** and `code`");
  await expect(editor.getByText("bold", { exact: true })).toHaveCSS("font-weight", "600");
  await expect.poll(() => layout()).toEqual(initial);
  await expect.poll(async () => (await position(prefix)).y).toBe(baseline.y);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("# Keep");
  await expect(editor.getByText("Keep", { exact: true }).last()).toHaveCSS("font-weight", "600");
  await expect.poll(() => layout()).toEqual(initial);
  await expect.poll(async () => Math.abs(await middle(prefix) - center)).toBeLessThanOrEqual(1);
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.insertText("Second line");
  await expect(editor).toContainText("Second line");
  await expect(frame).toHaveCSS("height", "100px");
  await expect.poll(async () => (await position(editor)).height).toBe(48);
  await expect.poll(() => middle(send)).toBe(center);
  await expect.poll(() => middle(add)).toBe(center);
  await expect.poll(async () => (await position(send)).y - (await position(editor)).y).toBe(56);
});

test("ordered list markers share columns with nested items and inline content", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await editor.locator("textarea").evaluate((input) => {
    const data = new DataTransfer();
    data.setData("text/plain", ["1. 第一行", "    a. 第二行", "        i. 第三行", "2. 最后一行"].join("\n"));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  });
  await expect(editor).toContainText("最后一行");
  await expect(editor.getByText("a.", { exact: true })).toBeVisible();
  const left = async (text: string) => (await horizontalBounds(editor.getByText(text, { exact: true }))).left;
  const origin = await left("1.");
  await expect.poll(() => left("2.")).toBe(origin);
  await expect.poll(async () => Math.abs(await left("a.") - origin - 24)).toBeLessThan(1);
  await expect.poll(async () => Math.abs(await left("第一行") - await left("a."))).toBeLessThan(1);
  await expect.poll(async () => Math.abs(await left("i.") - origin - 48)).toBeLessThan(1);
  await expect.poll(async () => Math.abs(await left("第二行") - await left("i."))).toBeLessThan(1);
  await expect.poll(() => left("最后一行")).toBe(await left("第一行"));
});

test("composer renders Markdown and reveals only the syntax being edited", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await page.keyboard.insertText("**bold** and `code`");
  const delimiters = editor.locator("span").filter({ hasText: /^\*\*$/ });
  await expect(delimiters.first()).toHaveCSS("font-size", "0.01px");
  await expect(editor.getByText("bold", { exact: true })).toHaveCSS("font-weight", "600");
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowRight");
  await expect(delimiters.first()).toHaveCSS("font-size", "15px");
  await expect(editor.locator("span").filter({ hasText: /^`$/ }).first()).toHaveCSS("font-size", "0.01px");
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(page.getByTestId("open-drawer")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText("a [x](https://example.org/very-long-path-to-the-project/hello/world) b");
  const frame = page.getByTestId("composer-bar");
  await page.keyboard.press("Home");
  for (let i = 0; i < 3; i++) await page.keyboard.press("ArrowRight");
  await expect(editor).toHaveCSS("height", "48px");
  await page.keyboard.press("Home");
  await expect(frame).toHaveCSS("height", "44px");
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
  await expect(editor).toHaveCSS("height", "24px");
  await page.keyboard.insertText(" **标题** and `code`");
  await expect(editor.getByText("标题", { exact: true })).toHaveCSS("font-weight", "600");
  await expect(editor).toHaveCSS("height", "24px");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(editor).not.toContainText("标题");
  await page.keyboard.press("Backspace");
  await expect(strip).toHaveCount(0);
  await expect(editor).not.toContainText("notes.md");
});

test("a long file name is shortened inside its attachment card", async ({ page }) => {
  await openSeededThread(page);
  const editor = page.getByTestId("composer-input");
  await editor.click();
  await editor.locator("textarea").evaluate((input) => {
    const data = new DataTransfer();
    data.items.add(new File(["frames"], "d5cd6086b49c74ef6ca2a2be7aa033a9_raw.mp4", { type: "video/mp4" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  });
  const card = page.getByTestId("composer-bar-attachments").getByTestId(/^composer-bar-attachments-/).first();
  await expect(card).toContainText("raw.mp4");
  await expect(card).not.toContainText("d5cd6086b49c74ef6ca2a2be7aa033a9");
  const outside = await card.evaluate((node) => {
    const box = node.getBoundingClientRect();
    return [...node.querySelectorAll("*")]
      .filter((child) => child.children.length === 0 && child.textContent?.trim())
      .map((child) => child.getBoundingClientRect())
      .filter((rect) => rect.left < box.left || rect.right > box.right).length;
  });
  expect(outside).toBe(0);
  await expect.poll(async () => (await card.boundingBox())?.width).toBeLessThanOrEqual(160);
  await page.keyboard.press("Backspace");
  await expect(card).toHaveCount(0);
});

test("slash commands reuse a warm checkout but never cross a worktree move", async ({ page }) => {
  const requested: string[] = [];
  let move = () => {};
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let seq = 0;
    let selected = "";
    let changed = false;
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.stream === "env") frame.seq = seq = Math.max(seq + 1, frame.seq);
      if (frame.result?.env_seq != null) {
        seq = frame.result.env_seq;
        const thread = frame.result.threads.find((item: { title: string }) => item.title === seededThread);
        selected = thread.thread_id;
        move = () => {
          changed = true;
          route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "thread_upserted", thread: {
            ...thread, worktree_path: "/other-checkout",
          } } }));
        };
      }
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "agent.workspaceCatalog" || !params.agent_id) return server.send(data);
      const name = selected === params.thread_id && changed ? "other-command" : "local-command";
      if (params.thread_id === selected) requested.push(name);
      route.send(JSON.stringify({ id, ok: true, result: {
        agent_id: params.agent_id, cwd: changed ? "/other-checkout" : "/repo", checked_at: 1,
        slash_commands: [{ name, description: "From this checkout" }],
      } }));
    });
  });
  const row = await openSeededThread(page);
  const input = page.getByTestId("composer-input").locator("textarea");
  const look = async (name: string) => {
    await input.fill("/");
    await expect(page.getByTestId(`mention-provider-${name}`)).toBeVisible();
    await input.press("Escape");
    await expect(page.getByTestId("mention-list")).toHaveCount(0);
    await input.press("ControlOrMeta+a");
    await input.press("Backspace");
    await expect(page.getByTestId("composer-input")).not.toContainText("/");
  };
  await look("local-command");
  await page.getByTestId("nav-review").click();
  await expect(page.getByTestId("review-page")).toBeVisible();
  await row.click();
  await look("local-command");
  expect(requested).toEqual(["local-command"]);
  move();
  await look("other-command");
  expect(requested).toEqual(["local-command", "other-command"]);
});

test("command and skill chips show only their names in the composer", async ({ page }) => {
  const title = "Check command and skill labels";
  await startScenario(page, "markdown", title);
  try {
    const editor = page.getByTestId("composer-input");
    await expect(page.getByTestId("copy-answer")).toBeVisible();
    await editor.click();
    await page.keyboard.insertText("/comp");
    await page.getByTestId("mention-command-compact").click();
    await expect(editor.getByTestId("reference-icon-command")).toBeVisible();
    await expect(editor.getByTestId("mention-chip-command:/compact")).toHaveText("compact");
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.press("Backspace");
    await page.keyboard.insertText("/rev");
    const skill = page.getByTestId("mention-skill-review");
    await expect(skill.getByText("review", { exact: true })).toBeVisible();
    await skill.click();
    await expect(editor.getByTestId("reference-icon-skill")).toBeVisible();
    await expect(editor.getByTestId("mention-chip-skill:/review")).toHaveText("review");
    await page.keyboard.insertText("@tools-rich");
    await page.getByTestId("mention-model:fake/tools-rich").click();
    await expect(editor.getByTestId("reference-icon-model")).toBeVisible();
    await page.getByTestId("plus-menu").click();
    await page.getByText("Reference a workspace file", { exact: true }).click();
    await expect(page.getByTestId("mention-list")).toBeVisible();
    await page.keyboard.insertText("modify");
    await page.getByTestId("mention-fixture/modify.txt").filter({ visible: true }).click();
    await expect(editor.getByTestId("reference-icon-file")).toBeVisible();
    const labels = editor.getByTestId(/^mention-chip-/);
    const gaps = await labels.evaluateAll(chips => chips.map((chip, index) => {
      const icon = chip.querySelector('[data-testid^="reference-icon-"]')!.getBoundingClientRect();
      const label = chip.querySelector("span")!.getBoundingClientRect();
      const previous = chips[index - 1]?.getBoundingClientRect();
      return { inner: label.left - icon.right, between: previous && chip.getBoundingClientRect().left - previous.right };
    }));
    for (const { inner, between } of gaps) {
      expect(inner).toBe(2);
      if (between !== undefined) expect(between).toBeCloseTo(4, 0);
    }
    await page.reload();
    await expect(editor.getByTestId("mention-chip-skill:/review")).toHaveText("review");
    await page.getByTestId("send").click();
    const sent = page.getByTestId(/^bubble-text-itm_/).filter({ has: page.getByTestId("reference-icon-skill"), visible: true });
    await expect(sent.getByText("review", { exact: true })).toBeVisible();
    await expect(sent).not.toContainText("/review");
    await expect(sent.getByTestId("reference-icon-skill")).toBeVisible();
    await expect(sent.getByTestId("reference-icon-model")).toBeVisible();
    await expect(sent.getByTestId("reference-icon-file")).toBeVisible();
    await expect(page.getByTestId("copy-answer").last()).toBeInViewport();
  } finally {
    await markDone(page, title);
  }
});
