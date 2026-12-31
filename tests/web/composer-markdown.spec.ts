import { expect, test, type Page } from "@playwright/test";

async function openEditor(page: Page) {
  await page.goto("/");
  await expect(page.getByTestId("sidebar")).toBeVisible({ timeout: 20000 });
  await page.getByTestId("nav-new").click();
  const editor = page.getByTestId("new-input");
  await editor.click();
  await expect(editor.locator("textarea")).toBeFocused();
  const enter = async (text: string) => {
    await page.keyboard.insertText(text);
    await expect(editor).toContainText(text);
  };
  return { editor, enter };
}

test("lists number, nest and end themselves as lines are added", async ({ page }) => {
  const { editor, enter } = await openEditor(page);
  await enter("1. alpha");
  await page.keyboard.press("Shift+Enter");
  await expect(editor).toContainText("2.");
  await enter("beta");
  await page.keyboard.press("Tab");
  await expect(editor).not.toContainText("2.");
  await page.keyboard.press("Shift+Enter");
  await expect(editor).toContainText("2.");
  await enter("gamma");
  await page.keyboard.press("Shift+Tab");
  await expect(editor).toContainText(/1\.\s*alpha\s*1\.\s*beta\s*2\.\s*gamma/);
  await page.keyboard.press("Shift+Enter");
  await expect(editor).toContainText("3.");
  await page.keyboard.press("Shift+Enter");
  await expect(editor).not.toContainText("3.");
  await enter("after");
  await expect(editor).toContainText(/gamma\s*after/);
});

test("headings grow and a link pasted over a word keeps the word", async ({ page }) => {
  const { editor, enter } = await openEditor(page);
  await enter("# Title");
  const title = editor.getByText("Title", { exact: true }).last();
  await expect(title).toHaveCSS("font-size", "20px");
  await page.keyboard.press("Shift+Enter");
  await enter("docs");
  await expect(editor.getByText("docs", { exact: true }).last()).toHaveCSS("font-size", "15px");
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowLeft");
  await editor.locator("textarea").evaluate((input) => {
    const data = new DataTransfer();
    data.setData("text/plain", "https://nsh.dev");
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  });
  await expect(editor).toContainText("[docs](https://nsh.dev)");
});
