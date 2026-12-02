import { expect, test, type Locator } from "@playwright/test";

async function horizontalBounds(element: Locator) {
  const box = await element.boundingBox();
  if (!box) throw new Error(`Missing bounds for ${element}`);
  return { left: box.x, center: box.x + box.width / 2, right: box.x + box.width };
}

for (const width of [1180, 420]) {
  test(`the transcript and composer share their reading axes at ${width}px`, async ({ page }) => {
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
    const task = await horizontalBounds(transcript.getByText("Verify sidebar interactions", { exact: true }).first());
    const user = await horizontalBounds(transcript.getByTestId(/^bubble-itm_/).first());
    const env = page.getByTestId("env-menu");
    expect((await horizontalBounds(page.getByTestId("plus-menu").first().locator("img").first())).center).toBe(prose.left);
    const envIcon = await horizontalBounds(env.locator("img").first());
    expect(envIcon.center).toBe(prose.left);
    expect(task.left).toBe(prose.left + 32);
    expect(placeholder.left).toBe(prose.left + 24);
    expect((await horizontalBounds(typed)).left).toBe(placeholder.left);
    expect((await horizontalBounds(env.getByText("repo", { exact: true }))).left).toBe(envIcon.right + 4);
    expect((await horizontalBounds(page.getByTestId("send"))).center).toBe(user.right);
    expect((await horizontalBounds(page.getByTestId("context-ring").locator("canvas"))).center).toBe(user.right);
  });
}
