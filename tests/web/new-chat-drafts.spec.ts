import { expect, test, type Page } from "@playwright/test";
import { selectSeededThread } from "./checkout";
import { deleteThread } from "./scenarios";

const rows = (page: Page) => page.getByTestId("draft-chat").filter({ visible: true });
const input = (page: Page) => page.getByTestId("new-input");

async function expectNewestFirst(page: Page, newer: string, older: string) {
  const top = async (text: string) => (await rows(page).filter({ hasText: text }).boundingBox())?.y ?? 0;
  await expect(rows(page)).toHaveCount(2);
  await expect.poll(() => top(newer)).toBeLessThan(await top(older));
}

async function write(page: Page, text: string) {
  await page.getByTestId("nav-new").click();
  await expect(input(page)).toContainText("Describe a task for the agent");
  await input(page).locator("textarea").fill(text);
}

test.beforeEach(async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
});

test("an unsent chat becomes its own row once it is left and survives a reload", async ({ page }) => {
  await write(page, "First idea");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.insertText("with a second line");
  await expect(input(page)).toContainText("with a second line");
  await expect(rows(page)).toHaveCount(0);
  await selectSeededThread(page);
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText("First idea");
  await expect(rows(page)).not.toContainText("second line");
  await write(page, "Second idea");
  await expect(rows(page)).toHaveCount(1);
  await page.getByTestId("nav-new").click();
  await expect(input(page)).toContainText("Describe a task for the agent");
  await expectNewestFirst(page, "Second idea", "First idea");

  await rows(page).filter({ hasText: "First idea" }).click();
  await expect(input(page)).toContainText("with a second line");
  await expect(rows(page).filter({ hasText: "First idea" })).toHaveAttribute("aria-selected", "true");
  await rows(page).filter({ hasText: "Second idea" }).click();
  await expect(input(page)).toContainText("Second idea");

  await page.reload();
  await expectNewestFirst(page, "Second idea", "First idea");
  await rows(page).filter({ hasText: "First idea" }).click();
  await expect(input(page)).toContainText("with a second line");
});

test("each unsent chat keeps its own permission and a fresh one starts from the defaults", async ({ page }) => {
  const permission = page.getByTestId("permission-menu").filter({ visible: true });
  const picker = page.getByTestId("new-agent-menu");
  await page.getByTestId("nav-new").click();
  await picker.click();
  const initial = await permission.getAttribute("aria-label");
  await permission.click();
  await page.getByRole("menuitemradio", { name: "Full access" }).click();
  await expect(permission).not.toHaveAttribute("aria-label", initial ?? "");
  const chosen = await permission.getAttribute("aria-label");
  await page.keyboard.press("Escape");
  await expect(permission).toBeHidden();
  await input(page).locator("textarea").fill("Run everything");
  await page.getByTestId("nav-new").click();
  await picker.click();
  await expect(permission).toHaveAttribute("aria-label", initial ?? "");
  await page.keyboard.press("Escape");
  await expect(permission).toBeHidden();
  await rows(page).click();
  await picker.click();
  await expect(permission).toHaveAttribute("aria-label", chosen ?? "");
});

test("back returns to the unsent chat that was left", async ({ page }) => {
  await write(page, "Come back to me");
  await selectSeededThread(page);
  await page.getByTestId("nav-back").click();
  await expect(input(page)).toContainText("Come back to me");
  await expect(rows(page)).toHaveAttribute("aria-selected", "true");
});

test("a discarded draft comes back with undo, and leaves for good once the notice is gone", async ({ page }) => {
  await write(page, "Maybe not");
  await selectSeededThread(page);
  await rows(page).hover();
  await page.getByTestId("draft-discard").click();
  await expect(rows(page)).toHaveCount(0);
  await expect(page.getByTestId("notice")).toContainText("Discarded “Maybe not”");
  await page.getByTestId("notice-action").click();
  await expect(page.getByTestId("notice")).toHaveCount(0);
  await expect(rows(page)).toContainText("Maybe not");
  await rows(page).click();
  await expect(input(page)).toContainText("Maybe not");
  await rows(page).hover();
  await page.getByTestId("draft-discard").click();
  await expect(input(page)).toContainText("Describe a task for the agent");
  await page.getByTestId("notice-action").click();
  await expect(input(page)).toContainText("Maybe not");
  await rows(page).hover();
  await page.getByTestId("draft-discard").click();
  await expect(rows(page)).toHaveCount(0);
  await write(page, "Not this either");
  await selectSeededThread(page);
  await rows(page).click();
  await expect(input(page)).toContainText("Not this either");
  await rows(page).click({ button: "right" });
  await page.getByTestId("draft-menu-discard").click();
  await expect(rows(page)).toHaveCount(0);
  await expect(input(page)).toContainText("Describe a task for the agent");
});

test("sending a draft turns its row into the chat", async ({ page }) => {
  await write(page, "Ship the draft");
  await selectSeededThread(page);
  await rows(page).click();
  await page.getByTestId("new-send").click();
  await expect(rows(page)).toHaveCount(0);
  await expect(page.getByTestId("thread-title")).toContainText("Ship the draft");
  await page.getByTestId("nav-new").click();
  await expect(input(page)).toContainText("Describe a task for the agent");
  await deleteThread(page, "Ship the draft");
});

test("the status filter hides unsent chats", async ({ page }) => {
  await write(page, "Filtered draft");
  await selectSeededThread(page);
  await expect(rows(page)).toHaveCount(1);
  await page.getByTestId("sidebar-options").click();
  await page.getByTestId("sidebar-status").click();
  await page.getByTestId("sidebar-status-draft").click();
  await expect(rows(page)).toHaveCount(0);
});
